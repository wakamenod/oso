# 0122. Agent review

- Status: Accepted, amended by 0121, 0127, 0160, 0163, 0167, 0184, 0199, 0201, 0241, 0284 and 0321;
  "Pasted messages are escaped, as amended" (2026-11-22); when its question takes an answer, by 0315's
  "A going takes no wait, as amended" (2026-12-25)
- Widths changed by [ADR 0199](0199-the-reviews-diff-aligned-and-marked.md): two panes go side by
  side from 104 columns and unified or stacked below 96, not 160 and 150; a review's gutter shows
  the files' line numbers, paired lines take `diff.changed` and filler rows a shade.
- Key changed by [ADR 0184](0184-continue-a-review-where-it-was-left.md): the review key is the
  agents menu's `v`, `C-c a v`, and the review menu its `V`, `C-c a V`.
- Date: 2026-11-12

## Context

The roadmap's M4 puts "review and worktree tools on the `oso mcp` bridge" under the Claude Code
integration ([ADR 0031](0031-claude-code-integration.md)), and ADR 0031 has oso own "review of
changes with comments sent back to the session as a bracketed paste". This ADR designs that
review. It is one of three M4 ADRs: ADR 0120 (the terminal, Proposed
on PR #198), ADR 0121 (sessions and spaces, not written yet) and this one.

The author reviews agent changes every day in their previous Emacs setup, and wants to finish and
improve that inside oso. There, a person reads what an agent changed, comments on lines and hunks,
sends the comments to the agent as one prompt, and the review follows as the agent edits more.
What it taught:

- **Everything ran on the UI thread.** `git` ran synchronously; blob reads, fontification and the
  MCP tools ran on the main loop. A 57-file review took 1.7 s to open, 0.7 s of it fontifying,
  and a re-read 0.7 to 0.8 s. Batching blob reads through one `git cat-file --batch` took them
  from 0.8 s to 0.05 s.
- **Timers froze it.** A repeating refresh timer froze the editor once; the fix was one one-shot
  timer that re-arms while input is pending, and refreshing only reviews on screen.
- **The re-anchoring held.** Comments are kept apart from the text and carried to their line on
  every refresh by the shape of each reading, not by guessing from nearby text (see "Comments").
  A comment whose line went is marked outdated, and comes back if the line does.
- **Agent tours were slow:** a tour that walked the hunks one tool call at a time took 13 to 35 s.
- **What it lacked:** per-hunk stage, revert or "viewed"; a review that survives a restart (an
  unmerged branch); line carrying when jumping to the source from the unified view; a size cap on
  the prompt sent.

What oso has, and does not have:

- No git integration yet. [ADR 0011](0011-git-integration.md) reads git's read-only information
  in-process with `gix` (not yet a dependency) and runs the `git` CLI for writes only in trusted
  projects, since running `git` in an untrusted repository can run commands from its config.
- Projects open restricted until `trust-project` ([ADR 0009](0009-project-trust.md),
  [ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md)).
- Only `oso-platform::process` spawns, with an allowlisted environment and standard input closed
  ([ADR 0047](0047-process-spawning-and-restart-handoff.md)). It is dev-only today; ADR 0120's
  step 2 ships it in release builds.
- The agent channel and `oso mcp` ship, off by default, and every command declares a reach
  ([ADR 0085](0085-agent-channel-and-oso-mcp.md)): anything that spawns a process or needs a person
  at the keyboard is `Person`. Nothing reaches a terminal's PTY from the channel (ADR 0120).
- `similar` is a release dependency of the tip crate, for comparing an emergency copy
  ([ADR 0064](0064-recovering-an-emergency-copy.md)), with a deadline and size bounds.
- Tree-sitter highlighting runs on two workers, per buffer, up to 2 MiB
  ([ADR 0111](0111-tree-sitter-highlighting.md)). Windows split
  ([ADR 0112](0112-window-splits.md)). The display model has no BlockMap yet.

Measured in the oso repository (905 files) on the author's Mac: `git diff --raw --numstat -z` over
347 changed files takes 70 ms; a baseline snapshot through a throwaway index takes 80 ms, and the
previous setup measured 25 ms for 206 files once the index's stat cache is copied in.

### What others do

- **The author's previous Emacs setup:** described above. Scopes from a menu (session changes,
  uncommitted, staged, unstaged, branch against base, a commit or range, a PR through `gh`). Line
  and hunk comments, re-anchored by shape, outdated kept and still sent. Sent comments stay, dimmed.
  A files pane with a filter. Eight MCP tools, all auto-allowed; the agent cannot write or edit the
  person's comments, but may remove them. No accept or reject.
- **hunk** (a terminal review viewer for agent changes): every input becomes one review document
  in one store that the UI, the agent API and extensions all change through named intents; the
  renderer keeps only geometry. File identity is by path, content identity apart. Watch mode
  debounces (200 ms quiet, 1 s at most), checks a cheap signature off the render path, and keeps
  the viewport, the selection, notes and an unchanged file's draft across reloads. Agent notes
  start hidden; feedback is pull-only; nothing stages or reverts; notes die with the window. Its
  triage example drops a hunk's decision when the hunk's content changes, "rather than silently
  transferring a decision to changed code". It refuses refs that look like options.
- **Claude Code Desktop's diff:** line comments collected into one batch and sent together; for
  the agent's own findings, "walk through findings", "fix this one" and "apply all".
- **magit:** hunk and line staging from the diff (`s`, `u`, `k` to discard, with a question), and
  `RET` visits the file at the line. Refinement of the current hunk, or of all.
- **GitHub:** per-file "Viewed" checkboxes that clear when the file changes, outdated comments
  kept on the old diff, threads with resolve, suggestions applied from a comment, and "Start a
  review" batching comments until one submit.

## Decision

### One review model (Q1)

- **A review is host-owned state, changed only through commands.** Every key, every agent tool and
  every refresh goes through the same functions, as hunk's store does and as oso's commands are
  plain functions over host-owned state. The model holds no geometry; windows keep their own
  places.
- **What a review holds:**
  - its scope and the project (root, git directory);
  - its files, in order: path, previous path for a rename, status, mode, whether binary, too large
    or withheld, and per file a *reading*: the old side's blob id, the new side's signature, and
    its hunks;
  - each hunk's lines (side, number, text) and its *content key* (see "Decisions");
  - comments and their threads;
  - decisions (staged, reverted, viewed), keyed by content;
  - the tour, if an agent gave one;
  - the generation of the last refresh, and which files are stale.
- **File identity is the path** (and the previous path for a rename), never content, so a file
  the agent rewrites is still the same file and keeps its comments. Content identity is the
  reading's signature, kept apart.
- **Several reviews may be open**, one per scope and project. Each has one review buffer.

### What can be reviewed (Q4, Q5, Q22)

| Scope | Old side | New side |
|---|---|---|
| Session changes | the baseline tree taken when the session started | a fresh snapshot of the working tree |
| Uncommitted | `HEAD` (the empty tree on an unborn branch) | the working tree, untracked files included |
| Staged | `HEAD` | the index |
| Unstaged | the index | the working tree |
| Branch against base | `merge-base BASE HEAD` | the working tree |
| A commit or a range | `X^` or `FROM^` (the empty tree for a root commit) | `X` or `TO` |
| A pull request | `merge-base BASE HEAD` of the PR's base and head commits (amended in step 12b) | its head commit |

- **The session baseline** is a tree written through a throwaway index, so the person's index and
  stash are untouched: copy the real index (keeping its modification time, so its stat cache
  applies and a racily clean entry is not missed), then with `GIT_INDEX_FILE` set to the copy,
  `git add -A --` and `git write-tree`. The copy is removed after. The tree id is kept with the
  review (see "Persistence").
- **The baseline is taken** when a session starts, through the session seam below. Until ADR 0121
  exists, the `claude` command of ADR 0121 takes it when it starts an agent in a trusted project,
  and `review-mark-baseline` takes it by hand (Q5).
- **The baseline is not referenced (Q4):** git keeps an unreachable tree for `gc.pruneExpire`, two
  weeks by default. A review whose baseline is gone says so and offers the uncommitted scope.
- **A pull request** is found with `gh pr view N --json number,title,baseRefOid,headRefOid,…` (and
  listed with `gh pr list`). Commits missing locally are fetched with `git fetch --no-tags
  --recurse-submodules=no --refmap= --no-write-fetch-head REMOTE pull/N/head` as objects alone
  (amended in step 12b, where it said "into `FETCH_HEAD` only"), no ref of the person's moved. When the PR's branch is the one checked out, the scope is branch against base
  instead, so the working tree shows, when that branch holds the PR's head commit (step 12b, as
  built: the old side stays the PR's own merge-base, and only the new side is the work tree).
  Posting to GitHub is not in this ADR.
- **The menu** (`C-c a V`, a float of choices as in ADR 0117 once it lands, a completing
  prompt until then) offers each scope with its file count, counted on a worker and
  filled in as each count comes. It remembers the last choice per project.

### Running git and gh

- **Only in trusted projects, only through `oso-platform::process`, never on the UI thread.** Each
  review has one thread that runs its git commands in order; counts for the menu run on a pool of
  at most 2.
- **The arguments are oso's.** Every run starts `git --no-pager -c core.quotePath=false`, and diff
  runs add `--no-ext-diff --no-textconv --no-color`. A revision a person typed or an agent gave is
  refused when it starts with `-` or holds a control character, then resolved to an object id with
  `git rev-parse --verify --quiet --end-of-options REV^{commit}`; only ids reach later commands.
  Paths always follow `--`. A PR number is digits only.
- **The environment** is the allowlist plus values oso sets: `GIT_OPTIONAL_LOCKS=0` (so a read
  never takes the index lock from the agent's own `git`), `GIT_TERMINAL_PROMPT=0`, and for `gh`
  `GH_PROMPT_DISABLED=1`, `GH_NO_UPDATE_NOTIFIER=1` and `NO_COLOR=1`. `GH_TOKEN` and `GH_HOST` are
  passed by name only when set.
- **What git reports is read as bytes:** the file list comes from `git diff --raw --numstat -z`
  (with `-M` for renames), paths NUL-separated, never parsed from patch headers. Old-side blobs
  come through one long-lived `git cat-file --batch` per review, fed object ids on its standard
  input. Every read is bounded (see "Cost and limits"), and a run past 10 s is killed and reported.
- So `oso-platform::process` gains a piped standard input and variables set by value. Both are
  amendments to ADR 0047 below.

### Restricted projects (Q3)

- **A restricted project gets no review.** `C-c a v` says "reviewing runs git, which this project
  is not trusted to run: `M-x trust-project`", and the agent tools answer the same. Nothing runs.
- Comments, decisions and saved reviews of a project that becomes restricted again stay on disk
  and come back when it is trusted.
- When `gix` lands for ADR 0011's in-process reads, an in-process review of the uncommitted,
  staged and commit scopes in restricted projects is a separate decision (open question).

### Diffing (Q2)

- **oso diffs in-process, with `similar`.** git gives the file list and the old blobs; the new
  side is the working-tree file, read as project search's preview reads one (from the root a
  directory at a time, no link followed, regular files only, no wait), or the blob for a commit,
  the index or a PR. The diff runs on a worker, per file, with `similar`'s Myers diff and a
  deadline, and groups into hunks with no context lines (as the previous setup's `-U0`); context
  is shown from the sides: three unchanged lines before and after each hunk, as GitHub shows
  them, and more on demand (step 13, amended on 2026-11-19).
- Why in-process: each file is diffed on its own, so a refresh re-diffs only files whose signature
  changed and on-screen files go first; the same sides feed intra-line refinement, highlighting
  and re-anchoring without a second read; and no patch text from git is parsed. Hunks need not be
  git's: staging builds its own patch (see "Decisions").
- **A file's signature** is the old blob id plus the new side's blob id, or, for a working-tree
  file, its device, inode, size and modification time (and its blob id when `git diff --raw`
  gives one). A file whose signature did not change is not read again.

### The views (Q6, Q7, Q8, Q9)

- **The review buffer** is a generated, read-only buffer, `*review: <scope> <project>*`, with a
  major mode of its own (`Review`) and its keymap. It is one continuous stream: each file's
  header (status, path, `+n −m`, comment counts, decisions), then its hunks, as the previous setup
  and hunk show it. The text is built on the review's worker as a rope with its display map
  (`oso_core::load::Builder`), so the UI thread does no O(n) work, and a refresh replaces one
  file's section as one edit.
- **The layout follows the width (Q6, the author's choice).** A review takes an area of the frame:
  one window, or a pair of windows (see Q7). The area shows the two sides side by side when its
  width is 160 columns or more, as hunk does, and the unified stream when it is narrower.
  - **Two panes** are the old side and the new side as two generated buffers in a pair of windows
    that scroll together: moving in one moves the other to the aligned row. Rows are aligned by
    filler rows the generated text holds, marked by a decoration that motion skips and comments
    refuse (Q7). Each pane is then at least 80 columns.
  - **The width is judged only when the review opens and when the area's width changes:** a split,
    a closed window, a resized frame or a new font size. Never while scrolling, moving or
    refreshing. A change is judged once the width has stayed the same for 100 ms, so dragging a
    frame's edge switches at most once.
  - **Hysteresis:** the area turns side by side at 160 columns or more and unified below 150. Between
    the two it keeps what it shows, so a width near the line does not flip back and forth.
  - **Switching keeps the place:** the cursor and each window's first row are carried by anchor
    (file, side, line), as a refresh carries them. A line only one side has goes to the nearest row
    of the other.
  - **`|` toggles** between unified and two panes (stacked when the area is narrower than 160
    columns), and from then on the review keeps the person's choice through resizes. `C-u |` turns
    the automatic layout back on.
- **Intra-line refinement:** within each change block of a hunk, removed and added lines are
  paired in order and diffed by words with `similar`, on the worker, on-screen first, drawn in
  `diff.refine-removed` and `diff.refine-added`. Only blocks of at most 100 lines a side and lines
  of at most 1 KiB are refined. (As built in step 3, part three: always on, with no key, refined
  on the review's thread as each file is read, within 50 ms a file.)
- **Syntax highlighting (Q8):** each side of a file is highlighted whole by oso's tree-sitter
  workers, as a document no buffer owns, then its runs are projected onto the review's rows.
  When the file is open in a buffer whose text is the new side, that buffer's highlights are used.
  On-screen files go first. Rows draw in the diff faces until highlights come, which recolour them
  without moving anything (ADR 0111). ADR 0111's limits hold: no file over 2 MiB, nothing that may
  hold secrets.
- **Comments are rows in the review buffer (Q9):** a card under the line or hunk it is on, built
  from the model, with the author's label drawn by oso in its own face and the text indented under
  it. A comment's text cannot start a card or a label, so an agent cannot write something that
  looks like the person's comment. Cards are read-only rows like filler rows.
- **The files pane:** `s` shows a narrow window on the left listing the files: status, `+n −m`,
  comment counts as the person's and the agent's, `!` for outdated, a mark for viewed and for
  decided hunks. `RET` goes to the file in the review. `/` filters the review by path, or by
  comment text, and `h` in the pane hides a file; hidden files keep their comments and the
  header says how many are hidden.
- **Jump to the source:** `RET` on a new-side line opens the file at that line, carried through
  edits made since the reading: the line is shifted through the hunks between the review's new
  side and the file's current text (the open buffer's, or the file's), counted on a worker for a
  file over 1 MiB. An old-side line goes to where it was removed. A line inside a changed span
  goes to the span's start. `C-u RET` opens the old side as a read-only buffer. (As built in
  step 3, part three: always counted on the review's thread; `RET` in a review of commits
  goes to the checkout's file as well, carried from the commit's side; `M-RET` shows the line's
  own side read-only; nothing of a file that may hold secrets opens from the review.)
- **Faces** join the theme table with their contrast rules ([ADR 0089](0089-built-in-themes-switched-at-run-time.md)):
  `diff.added`, `diff.removed`, `diff.refine-added`, `diff.refine-removed`, `diff.hunk-header`,
  `diff.file-header`, `review.comment-person`, `review.comment-agent`, `review.outdated`,
  `review.sent` and `review.decided`.

### Comments and re-anchoring (Q10, Q11)

- **A comment** has an id (never reused), an author (`Person` or `Agent`), a path, a side (old or
  new) and a line, or a whole hunk; the line's text (at most 4 KiB kept, with a hash beyond); the
  shape of the reading it was last placed in; its text; the comment it replies to; and its state.
- **States:** a draft (being typed), unsent, sent (dimmed, still shown), resolved (folded to one
  line), and outdated, which combines with the others. An agent's comment is also unread or read.
- **Re-anchoring is the previous setup's algorithm, ported.** Of each reading of a file, a shape
  is kept: the lines the diff takes out of the old side and puts into the new, by number, and the
  old side's blob id. The new side is then a sequence in which a line the old side had is its
  number there (an identity, not a text) and a line put in is its text.
  - Two readings against the same old side share every old line neither took out; those match by
    number. Only the lines put in between two shared lines are matched, by text, with each other
    (an LCS over those stretches).
  - When the old side changed (a commit under the uncommitted scope, a moved branch), the old
    blobs are diffed and old line numbers carried through those hunks first. When the old sides
    are unknown, lines match by text and order alone. When nothing can be said, nothing matches.
  - A line comment moves only to a line whose text is its own. A hunk comment carries each changed
    line of the hunk; if half or more went, it is outdated, else the hunk with most of them wins.
  - Nothing is guessed from surrounding text: a blank line or a lone brace reads like a hundred
    others.
- **Outdated comments are kept and shown** above the file's first hunk, with the line they were
  on, and are still sent. One comes back to its line if the line comes back.
- **The person comments** with `c` on a line or a hunk header, in a draft buffer in a float under
  the line, `C-c C-c` to keep and `C-g` to drop (the draft stays in the kill ring). `c` on an
  agent's comment starts a reply. `e` edits the person's own comment, which makes it unsent again;
  `k` removes it; `r` resolves a thread. `{` and `}` move between comments.
- **Agent comments are always shown (Q10),** in their own face and labelled with the agent's name,
  and the modeline shows how many are unread. `a` folds every agent card to its first line; it
  never hides them.
- **Who may change what (Q11):** an agent adds comments, replies to any comment, and edits,
  resolves and removes its own. It never edits, resolves or removes the person's. A reply takes
  its parent's anchor.

### Decisions: accept, reject, viewed (Q12, Q13, Q19)

- **Per hunk:** `a` accepts (stages; `A` as built in step 5), `x` rejects (reverts), `v` marks viewed. On a file header
  they apply to every hunk of the file. In the staged scope, `x` unstages.
- **A decision is keyed by the hunk's content:** its path and the exact text of its removed and
  added lines, not their numbers. A hash finds candidates and the text decides (Q19). When the
  agent rewrites the hunk, no hunk has that content any more, so the decision drops, and the file
  header says "2 decisions dropped: their hunks changed" until the person looks. A decision is
  never carried to changed code.
- **Accept stages exactly the hunk shown:** oso builds a patch from the review's hunk (with the
  context lines read from the old side) and runs `git apply --cached --unidiff-zero` (with no
  `--unidiff-zero`, as built in step 5) with it on
  standard input. If the file moved on since the reading, the index still gets what the person
  saw, or git refuses and the review says so.
- **Reject edits the file through a buffer (Q13):** the file is opened (or its buffer used), the
  hunk's new-side lines are checked to be where the reading put them, and replaced by its
  old-side lines as one undo step, then saved by the safe save
  ([ADR 0059](0059-safe-save-and-the-exit-guard.md)). If they are not there, it refuses: "that
  hunk changed; look again". A buffer with unsaved edits asks first.
- **Undo:** `u` in the review undoes the last decision: unstage what was staged (`git apply
  --cached -R` with the same patch), put back what was reverted (the reverse edit, checked the
  same way), clear a viewed mark. The review keeps its own list of decisions, at most 1,000.
- **Progress** shows in the header, after the current hunk's place ([ADR
  0201](0201-a-reviews-two-panes-show-whole-files.md)), in place of "7 of 12 hunks decided, 3
  viewed" (the author, 2026-12-20): `diff 3/8 accepted · 1 to send · 2 done · 1 viewed`. A part
  that is none is left out, and the order is that of need, as a narrow header cuts what comes last.
  `to send` counts the review's comments of the person's not sent, outside resolved threads.
- **Reach:** accept, reject, unstage and their undo spawn git or write files at the person's
  word, so they are `Person`. Viewed is the person's record of what they read, so it is `Person`
  too. No agent tool decides.

### Refresh while the agent edits (Q17)

- **What marks a review stale:**
  - a reviewed file's signature changes, by a look at the reviewed files' metadata once a second
    while the review is shown, as `loader::Watcher` looks at open files, and when the window gains
    the focus;
  - a `git diff --raw` signature that changes (files added or gone, the index or `HEAD` moved),
    checked every 2 s while the review is shown, on the review's thread;
  - a save in oso of a file under the project;
  - the agent finishing a turn or a tool that writes, through the turn seam below.
- **Debounced:** a refresh starts after 200 ms with no new mark, or 1 s after the first, as hunk's.
  One refresh runs at a time per review; marks during it make one more.
- **Off the UI thread, on-screen first:** the review's worker re-reads the file list, re-diffs
  only files whose signature changed, starting with those any window shows, re-anchors their
  comments, drops decisions whose content went, and sends each file's new section with the
  refresh's generation. A review no window shows is only marked stale, and refreshes when shown.
- **It never moves what the person has:**
  - each window keeps its first row by anchor (file, side, line, and offset), not by row number,
    and its cursors the same way; a cursor whose line went goes to the nearest line that stayed;
  - a draft is a buffer of its own, so a refresh never touches its text; if its line goes, it
    stays open and says it will be kept as outdated;
  - the files pane keeps its selection and filter;
  - nothing takes the focus, and no window scrolls to show a change. A hunk that changed since the
    person looked at it shows a `changed` mark in its header until they move onto it.

### Sending comments to the agent (Q16, Q21)

- **`C-c C-c` in the review** gathers every unsent comment of the person's, in review order, and
  shows the message in `*review message*` first, editable. `C-c C-c` there sends it; `C-g` sends
  nothing. Both are `Person`.
- **The message** begins "Review comments on the changes below. Please act on each of them." and
  names the scope. Each comment follows, as the previous setup wrote it:

  ````
  ## src/foo.rs  L42 (new)          (or L40-L48 for a hunk; "(outdated)" when it is)
  ```diff
  @@ -40,3 +40,7 @@
  …the hunk…
  ```
  In reply to the agent's #12: …
  Comment: …
  ````

  The fence grows longer than any run of backticks in the hunk. A hunk longer than 60 lines is cut
  to the 30 lines around the comment, saying so. The message is at most 256 KiB; past that the
  rest of the comments stay unsent, and the preview says how many.
- **After sending,** the comments are marked sent and stay visible, dimmed. The next send carries
  only new ones. An edited comment is unsent again.
- **Where it goes** is the delivery seam below: a bracketed paste into the session's terminal,
  sanitized as ADR 0120 sanitizes any paste, and not submitted, so the person reads it in the TUI
  and presses Enter. Until the terminal exists, the message goes to the kill ring and the preview
  says to paste it.
- Comments on a file that may hold secrets go with the file and line, without the hunk.

### The seams to ADR 0120 and 0121

These sit in the tip crate's `review` module as small traits with one implementation each until
the other ADRs land, so review is built and tested from git and files alone:

- **Deliver:** where a message goes. Now the kill ring; with ADR 0120, the bracketed paste into a
  terminal the person picks (the one `claude` started, by default); with ADR 0121, the session the
  review belongs to.
- **Turns:** "the agent finished a turn" and "a tool that writes finished", which mark the review
  stale. Now nothing (the watching above covers it); with ADR 0121, the Stop and PostToolUse hooks.
- **Sessions:** "a session started in this worktree" (take the baseline) and "which review is this
  agent's" (for the tools). Now the `claude` command and `review-mark-baseline`, and the review
  shown, else the one used last; with ADR 0121, the session's id carried by the bridge.

### Agent tools in `oso mcp` (Q14, Q15, Q20)

New channel methods, each a tool of `oso mcp`, with its reach as ADR 0085 counts it. Read tools
answer while the channel waits for the person, as `state` does; the others wait as `run` does.

| Tool | Reach | What it does |
|---|---|---|
| `review_list` | Look, read-only | the open reviews: id, scope, project, counts, whether stale |
| `review_read` | Look, read-only | one review's structure: files, hunk ids and ranges, `+/−`, decisions, comment counts; patch text only when asked for, per file or hunk, at most 256 KiB a call |
| `review_comments` | Look, read-only | comments with id, author, place, text, replies, state; by author, file or state |
| `review_navigate` | Look | moves a review window to a file, hunk, line or comment, or the next or previous comment, without taking the focus |
| `review_comment` | Change | adds a comment on a line or hunk, or a reply; a batch of at most 100, checked whole before any is added; a line not in the diff is refused, naming the lines that are |
| `review_edit_comment` | Change | edits, resolves or removes one of the agent's own comments |
| `review_tour` | Change | gives an ordered tour (see below) |
| `review_open` | asks the person | asks to open a review of a scope (Q15) |

- **There is no tool to accept, reject, stage, revert or mark viewed** (Q12). An agent that thinks
  a hunk should go says so in a comment.
- **`review_open` asks (Q15):** opening runs git, which the channel never does by itself, so it
  opens an `Agent:` question as ADR 0085's saves do: "Agent: open a review of uncommitted changes in
  oso? (y or n)", from the keyboard only, after 500 ms with no key. `y` opens it in a window beside
  the selected one, without selecting it.
- **The tour (Q20):** one call gives at most 50 stops, each a place and a note of at most 4 KiB.
  The stops become agent comments of the kind `tour`, in order. The modeline shows `Tour 2/7`;
  `n` and `p` step. At a stop, `f` adds the person's comment "Fix this." there (editable), and `F`
  adds it at every stop not yet answered: Claude Code Desktop's "fix this one" and "apply all",
  sent as any comments are.
- **Withheld:** a file that may hold secrets is listed by path and counts only; its lines are
  never in `review_read`, `review_comments` or a tour. While a review shows such a file's lines,
  the channel waits as for a secret buffer.
- **Instructions:** the bridge's server instructions say to open a review only when the person
  asks, to read structure first and patch text only when needed, to batch comments, and not to
  comment on every hunk. They come from the running oso, so they match its build.

### Secrets and display

- A file whose path matches the secret patterns shows in the review as a header with its counts
  and "may hold secrets: `RET` to show". Showing it is `Person`, makes the review buffer one that
  may hold secrets while shown, and its lines are never highlighted, saved with the review or put
  in a message.
- Paths, file text and comment text are drawn by the same rules as any buffer's: invalid bytes as
  `\xNN`, bidirectional and invisible characters shown
  ([`ui.md`](../ui.md#bidirectional-and-invisible-characters), [ADR 0066](0066-text-stays-in-logical-order.md)).

### Persistence (Q18)

- **A review is saved as it changes,** on a thread, to `reviews/` in the per-user state directory
  ([ADR 0108](0108-the-user-configuration-file.md)), a private directory (mode `0700`, files `0600`,
  with access lists counted as for emergency copies). One file per project and scope, JSON Lines
  through `serde_json`: the scope, the baseline tree id, comments with their shapes, decisions with
  their content, viewed marks, the tour, the filter and the place.
- **It comes back** when the same scope of the same project opens again, re-anchored to the new
  reading, and `review-resume` lists saved reviews. Killing a review with unsent comments says
  "3 unsent comments kept; `review-resume` brings them back".
- **Bounds:** at most 16 MiB a review; a review not opened for 30 days is removed. No line of a
  file that may hold secrets is stored.

### Cost and limits

Budgets, measured on the author's Mac by a new `review` scenario of the performance harness (its
thresholds need the author's approval):

- **A 57-file, 5,000-line review shows its first screen within 100 ms** of `C-c a v` (as "startup
  to first frame"), git's runs included, and is whole (every file diffed, refined and highlighted)
  within 500 ms, on workers.
- **The UI thread** spends at most 2 ms swapping in one file's section and never more than 4 ms in
  one turn; keys in a review meet the 8 ms key-to-photon budget.
- **A refresh after one file changed** costs one `git diff --raw` and that file's diff, and shows
  within 100 ms of the debounce ending. UI work is proportional to that file's rows.

Limits for crafted input, each saying what it hides:

- **Files:** at most 10,000 listed and 32 MiB of `--raw` output; past that the review says how
  many more there are.
- **A side:** at most 8 MiB and 200,000 lines is diffed, with a 1 s deadline per file; past any of
  these the file shows its sizes and "too large to show: `RET` opens it".
- **Binary:** a NUL in the first 8,000 bytes (git's rule) or `-` in `--numstat` shows the sizes
  only. A submodule shows its commit ids. A link shows its target's text, as git does, and is never
  followed.
- **Lines:** a line over 64 KiB is drawn as any long line is (ADR 0099); it is not refined, and a
  comment keeps 4 KiB of its text and a hash.
- **The review's text** is at most 64 MiB; past that, files collapse to their headers and open one
  at a time.
- **Context (step 13):** at most 10,000 unchanged lines shown a press and 256 stretches asked a
  file; a side's line starts are kept every 32 lines.
- **Comments:** at most 10,000 a review and 64 KiB each. **Agent input:** as the channel's, 1 MiB a
  request.
- **`gh` output** is at most 1 MiB, parsed with `serde_json`.

### Crates and layers (Q1)

- **`oso_core::review`** (new module, pure, no `unsafe`, no I/O): the model, the commands' state
  changes, shapes and re-anchoring, content keys, the files pane's and filter's state. The LCS that
  re-anchoring needs is handed in as a function by the caller, so `oso-core` takes no new
  dependency. It sits on `guardrails/layers.txt`'s `oso-core` line with `project`, and
  `editor` holds the open reviews.
- **`crates/oso/src/review/`** (new tip-crate module): the git and `gh` runner, the diff worker
  (`similar`), the seams, persistence's file format (the thread that reads and writes it is the
  app's, `app/reviews/store.rs`, as built in step 6), and the channel methods' bodies. A new line entry beside
  `walk` in `[oso]`.
- **`oso-syntax`** gains documents no buffer owns, for the old side and files not open (new public
  API, this ADR; its items are approved at step 8).
- **`oso_core::window` and `oso_core::editor`** gain a pair of windows that scroll together (new
  public API, this ADR; its items were approved at step 10). `oso_core::frame` keeps the pair in
  its tree with nothing public.
- **`oso-platform::process`** gains a piped standard input and variables set by value.
- **No new crate, no new crate edge, no new dependency** on the recommended options.

### Keys

In a review buffer (accept is `A`, as built in step 5): `n`/`p` hunk, `N`/`P` file, `{`/`}` comment, `c` comment, `e` edit, `k`
remove, `r` resolve, `a` accept, `x` reject, `v` viewed, `u` undo a decision, `s` files pane, `/`
filter, `|` two panes, `RET` source (`C-u RET` the old side, as built in step 3; `M-RET` the
line's side as read), `g` refresh now, `C-c C-c` send, `q` bury, and `[`/`]` more unchanged lines
above or below, `=` a whole gap (step 13). `C-c a v` opens the
menu. The exact keys are settled in step 3 with the author.

## Steps

One PR per step; each passes `just ci` and, where it touches the window, `just e2e`.

1. **The model and re-anchoring** in `oso_core::review`, with property tests ported from the
   previous setup's cases. No UI.
2. **Git and diffing:** the process module's additions (after ADR 0120 step 2 ships it; that step
   already added variables set by value, `Spawn::set`, so only a piped standard input is left), the
   review's thread, the scopes (session, uncommitted, staged, unstaged, branch, commit, range), the
   baseline, `similar` diffs and the limits. Unit tests against temporary repositories.
3. **The unified view:** the review buffer, its mode and keys, the menu, comments and drafts,
   jumping to the source, refinement, the `review` performance scenario.
4. **Refresh:** watching, debouncing, on-screen first, keeping places and drafts; end-to-end flows
   that edit files under an open review.
5. **Decisions:** accept, reject, viewed, undo, progress.
6. **The files pane, the filter and persistence.**
7. **Agent tools:** the channel methods, the `oso mcp` tools and instructions, the tour, guard tests
   for authorship and reach.
8. **Documents no buffer owns, in `oso-syntax`** (Q8): parsing and highlighting a text that is not a
   buffer's, scheduled with the shown buffers, under ADR 0111's limits and secret rules. A new
   public API of `oso-syntax`; its items (expected: a document id apart from a buffer id, opening a
   document from a rope snapshot and a language, closing it, and its reports) are listed for the
   author's approval when this step starts.
9. **Highlighting the sides in the review:** projecting each side's runs onto the review's rows,
   on-screen first, and reusing an open buffer's highlights.
10. **A pair of windows that scroll together, in ADR 0112's tree** (Q7): two windows that move by
    a row map their owner gives, closed and resized together. A new public API of
    `oso_core::window` and `oso_core::editor`, with nothing public in `oso_core::frame`; its items
    (making and breaking a pair, the row map's type, and how a pair is laid out and saved across
    a restart) were approved when this step started (see "As built").
11. **The two-pane view and the automatic layout** (Q6): the filler rows, the 160 and 150 column
    rules, judging the width only on a change of it, and `|`.
12. **Sending:** the message and its preview, and the Deliver seam's terminal implementation once
   ADR 0120 lands. PRs through `gh` come here too.
13. **Context lines** (amended on 2026-11-19): three unchanged lines around each hunk, gaps that
    show more on demand, and hunks whose context meets shown together (see "As built").

## Questions

Recommended option first.

1. **Where the model lives.** (a) `oso_core::review`, pure, with the LCS handed in; git, diffing and
   workers in the tip crate: unit-testable, no new dependency in `oso-core`, one new module each
   side. (b) The same, with `similar` added to `oso-core`: simpler code, but a new dependency edge
   for the core. (c) All in the tip crate: no new core module, but the model's tests need the tip
   crate and agent tools and keys share less.
2. **Diff engine.** (a) In-process `similar` over blobs from `git cat-file --batch` and files read
   by oso; git gives the file list: per-file refresh, one read feeds refinement, highlighting and
   anchoring, no patch parsing; hunks may differ from `git diff`'s. (b) Parse `git diff` output:
   git's exact hunks, but every refresh re-runs and re-parses the whole diff, and paths in headers
   need unquoting. (c) `gix` for all of it: works in restricted projects, but a large new
   dependency, and ADR 0011's check that it skips config commands is still open.
3. **Restricted projects.** (a) No review; say why and point to `trust-project`: no git runs, as
   ADR 0011 requires. (b) A review only of files open in oso against their text on disk: no git,
   but a different feature with the same name. (c) In-process reads with `gix` now: a review
   everywhere, at the cost of (2c).
4. **Keeping the baseline from gc.** (a) Unreferenced, with git's two-week grace, and said when
   lost: writes nothing in the person's refs. (b) A ref under `refs/oso/`: never lost, but writes
   into the person's repository, shows in `git log --all` and must be cleaned up.
5. **When the baseline is taken before ADR 0121.** (a) By the `claude` command in a trusted project,
   and by `review-mark-baseline`: automatic for the main case. (b) Only by the command: nothing
   runs that the person did not ask for, but easy to forget.
6. **Default layout.** (a) Unified, `|` for two panes: one stream fits any width and matches the
   previous setup's default. (b) Side by side when the window is 160 columns or wider, as hunk does:
   better on a wide screen, but the layout changes with the window.
7. **Aligning two panes.** (a) Filler rows in the generated text, and two windows that scroll
   together: works without a BlockMap; needs a window pairing in ADR 0112's tree. (b) Wait for the
   BlockMap: cleaner, but the two-pane view waits for it. (c) No alignment, as ediff: simplest, but
   the previous setup found scrolling one side alone confusing.
8. **Highlighting the sides.** (a) Whole sides on the tree-sitter workers, as documents no buffer
   owns, on-screen first: correct inside strings and comments; new `oso-syntax` API and up to two
   parses a file. (b) Only the hunks' text: cheap, but wrong where a hunk starts inside a string or
   comment. (c) None at first: fastest to build, but the author's review had it.
9. **Comment cards.** (a) Read-only rows in the review buffer: works now and is searchable. (b)
   BlockMap blocks: no rows in the text, but waits for the BlockMap. (c) Only a mark and a float on
   demand: compact, but comments are not read in place.
10. **Agent comments.** (a) Always shown, with an unread count; `a` folds them: nothing the agent
    wrote is missed. (b) Hidden until `a`, as hunk does: quieter, but notes go unseen.
11. **What an agent may do with the person's comments.** (a) Reply only: the person's words and
    their state stay theirs. (b) Also remove one it dealt with, as the previous setup allows: tidier,
    but an agent steered by what it read can make a request disappear. (c) Also resolve: less
    noise, and still visible, but the person no longer decides what is done.
12. **Agent and decisions.** (a) Never: accept, reject and viewed are `Person`; the agent comments.
    (b) A per-review setting that lets the agent stage (never revert): faster for trusted work, but
    a staged hunk is one commit away from history. (c) Let the agent mark viewed: harmless to files,
    but "viewed" stops meaning the person read it.
13. **How reject reverts.** (a) An edit through the file's buffer, saved safely, checked against the
    reading: undoable in the buffer and the review, and works with unsaved edits. (b) `git apply -R`
    on the working tree: simpler, but bypasses the buffer and the safe save, and an open buffer
    then reloads.
14. **Reach of the agent's comment tools.** (a) `Change`, separate tools, not marked read-only: the
    agent's own permission rules can allow reading and keep asking for writing. (b) `Look`: comments
    change no file, but a person who allowed "look" would allow writing into their review.
15. **May an agent open a review?** (a) Through an `Agent:` question: one keypress, nothing runs
    without the person. (b) Never; the agent asks in chat and the person opens it: no question, but
    slower. (c) Freely: smoothest, but against ADR 0085's rule that a channel action never starts a
    process.
16. **The preview before sending.** (a) Always: the person sees exactly what goes into the
    terminal. (b) Only with `C-u`, as the previous setup: one key less, but a paste is unseen.
17. **Watching for changes.** (a) Polling the reviewed files' metadata each second and a
    `git diff --raw` signature every 2 s while shown, plus saves and the turn seam: no dependency.
    (b) Native file events (`notify`, a new dependency): quicker to notice, but a new crate, and
    large trees need many watches. (c) Only saves, the turn seam and `g`: cheapest, but edits made
    from a shell go unseen.
18. **Persistence.** (a) Saved automatically, kept 30 days: nothing is lost on a restart. (b) Saved
    on request: fewer files, but a crash loses comments. (c) None, as hunk: simplest, the most
    common loss its users report.
19. **Decision identity.** (a) The exact text of the hunk, found by a hash: a decision can never
    move to changed code. (b) A 64-bit hash only: smaller, but a crafted hunk could match it.
20. **The tour.** (a) One call with all stops; the person steps, with "fix this" and "fix all": no
    round trip per stop. (b) The agent navigates stop by stop: it can adapt, but each stop costs a
    turn (13 to 35 s per tour measured).
21. **What the message carries.** (a) Each comment with its hunk, cut past 60 lines, at most
    256 KiB: the agent acts without another tool call. (b) Comments with places only: smaller, but
    the agent must read the diff again.
22. **Pull requests.** (a) Fetch missing commits into `FETCH_HEAD` only, in trusted projects, as a
    `Person` command: no ref of the person's moves. (b) Only commits already present: no network
    through git at all, but most PRs need a fetch first.

### Dependencies

None on the recommended options. The alternatives that would add one: `gix` (2c, 3c), `similar` in
`oso-core` (1b) and `notify` (17b). Each would go through the `add-dependency` skill and the
author's approval.

## The author's choices

The author answered every question on 2026-11-12, through the coordinator: (a) for each, but Q6.

- **Q6: (b).** Side by side automatically when the review's area is wide enough, unified otherwise,
  and `|` still toggles. The threshold is 160 columns, with unified again below 150, and the width
  is judged only when it changes, never while scrolling (see "The views").
- Q7 (a) and Q8 (a) add a pair of windows to ADR 0112's tree and documents no buffer owns to
  `oso-syntax`. Each is a step of its own (steps 8 and 10), whose public API is listed for approval
  when it starts.
- The rest, as recommended: the model in `oso_core::review` (Q1); in-process `similar` (Q2); no
  review in restricted projects (Q3); the baseline unreferenced (Q4) and taken by the `claude`
  command and `review-mark-baseline` (Q5); comments as rows (Q9), agent comments always shown (Q10),
  the agent replying only to the person's comments (Q11); accept, reject and viewed for the person
  only (Q12); reject through the buffer (Q13); comment tools `Change` (Q14); `review_open` through
  an `Agent:` question (Q15); always a preview (Q16); polling (Q17); automatic persistence for 30
  days (Q18); decisions by exact text (Q19); a tour in one call with "fix this" and "fix all" (Q20);
  hunks in the message (Q21); PR commits fetched into `FETCH_HEAD` only (Q22).

## Changes to accepted ADRs

- [ADR 0011](0011-git-integration.md), "Read-only information (branch, status, diff gutter) is
  read in-process with `gix`": a review's diffs and file lists are read by the `git` CLI through
  the process module, only in trusted projects, as write operations are. The diff gutter and
  status in restricted projects stay as ADR 0011 says.
- [ADR 0047](0047-process-spawning-and-restart-handoff.md), "Standard input is closed": a caller
  may pipe standard input; and "the names the caller gives": a caller may also set variables by
  value. Each spawn's log line names the variables set, without their values.
- [ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md), "The answer is one row and
  scrolls sideways" and `RET` giving the answer: a review comment's draft is a prompt whose answer
  takes up to 10 rows, as many as its text wraps into, and `RET` breaks a line in it; `C-c C-c`
  keeps it (step 3). And the `C-g` chain: `C-g` in a draft copies its text to the kill ring
  before it closes the draft (step 3).
- [ADR 0074](0074-the-kill-ring-and-the-clipboard.md), what goes to the OS clipboard: a removed
  thread that holds an agent's text stays in oso's kill ring and goes to no clipboard (the
  author's Q-G (a)), and a draft's `C-g` copy goes to no clipboard either, as an entry of its own
  that no kill appends to (step 3).
- [ADR 0085](0085-agent-channel-and-oso-mcp.md), "What the channel can do" and the `oso mcp` tool
  list: the review methods and tools above join them, with the reach given for each.
- [ADR 0090](0090-oso-dev-carries-unsaved-text.md), the state a restart carries: it
  gains an optional `reviews`, each review its windows show by root and scope, which the new
  instance opens again; one this does not write is left out, never refusing the restart
  (step 6).
- [ADR 0103](0103-soft-wrap-in-a-window.md), "A prompt's window never wraps": a review comment's
  draft's window wraps, as a tiled window does (step 3).
- [ADR 0111](0111-tree-sitter-highlighting.md), "the worker a tree per buffer": the workers also
  parse documents no buffer owns, a review's sides, under the same limits and secret rules. And
  the contrast tests: syntax faces, and plain text, are also checked at 7:1 on a review's added
  and removed bands, where a side's highlighted lines draw them (step 9). And "reports go only
  when the highlights changed": a buffer's report also goes once for each epoch and revision its
  whole text is highlighted at, even with nothing new, saying it is done (step 9).
- [ADR 0112](0112-window-splits.md), the window tree: it gains a pair of windows that scroll
  together and are closed and resized together.

## Pasted messages are escaped, as amended

Amended on 2026-11-22, through the coordinator, with ADR 0121's "Composed text, as amended",
which gives the rule (ADR 0165's step 2 Q5 (a), applied to terminals by part 2f's Q2 (a)) and
why.

- **The message of the person's comments,** and a pull request's checks and threads (step 6b),
  are escaped as every send is before they are pasted: a leading `/` gets a space, and a
  word-initial `@` a `\`. A comment that quotes `@PATH` reaches the session as text, not as
  the file.
- **To a native session** (ADR 0165), the message goes into its composer at point, not sent,
  as the paste is not submitted.

## Files in GitHub's order, as amended

Amended on 2026-12-14, through the coordinator, at the author's word.

- **A review lists its files as GitHub's "Files changed" page lists a pull request's,** so that
  a review reads in the same order in both: the files pane, the review buffer and its two panes,
  `n` and `p`, and `C-c C-c`'s message, which follows the buffer's rows. git's own order,
  bytewise by path, mixes a folder's files in among its neighbours' (`review.rs` before
  `review/scope.rs`).
- **The rule** (`oso_core::review::path_order`) is the order the signed-in page showed for
  pull request #209, whose diffs follow its tree; GitHub's API and its signed-out page keep
  git's order. Paths compare one component at a time. At the first that differs, a folder
  comes before a file. Two folders compare by name with a `/` after it, so `oso-platform/`
  comes before `oso/`. Names compare with ASCII letters folded to lower case, then as bytes,
  so `clippy.toml` comes before `Justfile` and two paths are equal only when their bytes are.
  Digits compare as bytes (`file10` before `file2`).
- **A rename or copy** sorts by its new path. The listing is sorted once, on the review's
  thread, after git's records are read: the first 10,000 files git writes are kept, then
  sorted. Files gone from the listing that keep comments follow the listed ones in the same
  order, as do the comments a send gathers past the text's limit.
- **Saved reviews** are unchanged: they keep no order, and a saved place is a file's path and
  line, so a review saved before opens at the same place, its files in the new order.
- **Public items:** `oso_core::review::path_order`.

## Consequences

- The review is the first feature to run git, so it carries the git safety rules (option-like
  revisions refused, ids only, `--end-of-options`, `--no-ext-diff --no-textconv`, no locks taken)
  for the porcelain that follows in M4.
- A review never stalls typing: git, reading, diffing, refinement and highlighting run on workers,
  and the UI thread swaps in a file's section at a time.
- Restricted projects get no review until they are trusted, or until an in-process path exists.
- An agent can read the review, point at places, comment, reply and give a tour, but cannot
  decide, change the person's comments, or run git without the person's `y`.
- Review state is written to the state directory, and holds code text from the reviewed files.
- Two new public APIs wait for the author's approval at the start of their steps: documents no
  buffer owns in `oso-syntax` (step 8) and a pair of windows in `oso_core::window` and
  `oso_core::editor` (step 10, approved 2026-11-13).
- Follow-up: the BlockMap if comments move there, ADR 0121's session and turn seams, posting to
  GitHub, and in-process review with `gix`.

## Alternatives considered

- **A read-only viewer, as hunk:** simpler and safe, but the author wants accept and reject, and
  hunk's own users ask for them.
- **Comments hidden in a side buffer, not in the diff:** the comments would be read apart from the
  code they are about.
- **Sending each comment as it is written:** no batching, and nothing to look over first.
- **Pull-only feedback, as hunk:** the person has to tell the agent to read their notes.
- **Re-anchoring by nearby text (fuzzy):** a blank line or a brace matches anywhere, and a comment
  lands on the wrong line silently.
- **Rebuilding the whole review on each refresh:** the previous setup's 0.7 s re-read; cost must
  follow what changed.
- **Running `git diff` in restricted projects with config commands turned off by `-c`:** git's
  config can name more programs than oso can list, which is why ADR 0011 keeps git out of
  untrusted repositories.
- **A review in the terminal, by running hunk or a similar tool in a PTY:** a second UI with its
  own keys, and its state out of oso's commands and channel.

## As built

### Step 1: the model and re-anchoring

`oso_core::review` (`review.rs`, with `shape`, `map`, `carry`, `comment` and `decision` under
it), on `project`'s row of `guardrails/layers.txt`. It uses only `std`. The author approved its
public items as listed in the plan (with `Applied::marks_changed` added later, item 12), and
answered its questions (a), then those of its reviews:

1. **Paths are bytes** as git gives them with `-z` (`&[u8]`, `/` on every OS), so a name that is
   not UTF-8 goes through unchanged.
2. **No per-edit numbering.** The previous setup counted lines that share a number, for diffs made
   by joining a patch per edit. oso diffs each file against one old side, so a number names one
   line, and that case is not ported.
3. **A commented line is compared whole.** This changes the rule in "Comments and re-anchoring":
   in memory, a comment keeps the reading its line is in (the one it was last placed in), and
   its line there is compared with the line it is carried to, on the worker. **A saved review
   keeps its readings' lines whole too (step 6, Q-E (a)), in place of the first 4 KiB, the
   length and a hash of the rest planned here:** oso-core has no stable hash, and one written
   for it could be forged by whoever reads the file. `MAX_KEPT_LINE` went with it.
4. **Removing a comment removes its replies.** The person removes any comment; an agent removes
   only its own, and is refused when a reply is the person's. Both edit only their own comments.
   **An agent resolves or reopens** only its own comment, and only while no reply in its thread
   is the person's.
5. **`editor` holds no review yet.** It gets one in step 3, when a command first needs it.
6. **The nearest line that stayed** (where a cursor goes when its line went) waits for step 4.
7. **Hunks must have an old line between them,** as any diff with no context gives them, and end
   below the last 32-bit number. `Shape::new` checks the order and the numbering, and refuses the
   rest.
8. **A bad matcher result is thrown out** for its stretch: pairs out of range, out of order or of
   unequal lines match nothing there.
9. **Hunks with one text keep their own decisions:** the first of them in one reading goes to the
   first in the next, and so on. A decision stays keyed by content, and stays on the hunk shown.
10. **A file keeps at most 16 earlier readings** (`MAX_KEPT_READINGS`) for its outdated comments
    to come back by. Comments on older ones stay outdated for good and let their reading go.
11. **A file put in against a blob carries nothing.** When one reading's old side is no file and
    the other's is a blob (a new file once committed, or a file deleted and put back), no line
    of the one is a line of the other, and lines that read alike are not taken for the same: the
    comments on them go outdated. Two readings of a file put in share their empty old side.
12. **Applying says two things apart:** `again`, when comments were added since the snapshot
    (they are outdated until carried, and not counted), and `marks_changed`, when decisions or
    viewed marks changed meanwhile and the current ones were carried in their place.
13. **A hunk comment's lines are checked like a line comment's:** each counts only where its
    text is its own.
14. **A line's bytes include its terminator** (`\n`, and a `\r` before it), so a change of line
    ending or of the newline at the end of the file is a change of the line.
15. **Later steps add:** `Review::take_released` in step 4, so the host lets go of old readings
    off the UI thread; and in step 7, a check that an agent's comment names the reading it was
    read in, and an agent identity (`open-questions.md`). The approved names stay.

What was built:

- **A `Shape`** is a reading's old side (`Base`: a blob, no file, or unknown) and its hunks with no
  context, checked by `Shape::new`. `line` and `hunk_at` find the lines a diff shows by halving.
- **The `LineMap`** is the previous setup's algorithm, but it walks the hunks' edges instead of
  each line. Whether an old line is shared changes only at an edge of a hunk of either reading, or
  of the hunks between the old sides. So the shared lines come as runs between the sorted edges,
  and only the lines put in between two runs go to the matcher. The cost follows the hunks and the
  lines they put in, not the file's length. A property test checks it against a line-by-line
  reference of the previous setup's algorithm, over same, moved and new old sides.
- **The LCS is a closure,** `FnMut(&[&[u8]], &[&[u8]]) -> Vec<(usize, usize)>`, given only the
  lines put in on each side, and it must bound its own work (the tip crate's diff has a deadline).
  The hunks between two old blobs come in as `BaseHunk`s when `base_pair` names two different
  blobs, and nothing is carried when the caller has none.
- **Carrying runs in three parts:** `Review::carry` takes a snapshot on the UI thread (a reference
  to each comment's reading, and the marks when a hunk is marked). `Carry::run`, on a worker,
  builds one map per reading carried from, places each anchor once (a thread's replies share it),
  hashes the new hunks and carries the marks. `Review::apply` writes the result by id. A snapshot
  taken before another reading was applied changes nothing and says `again`.
- **Decisions** are a mark per hunk of the current reading, so a lookup is an index. The marks are
  carried by a hash of each hunk's removed and added lines (the review's `RandomState`), and the
  text decides. Viewed is kept apart from accepted and rejected. Marks whose text left the reading,
  or whose file left the review, are counted in `dropped` until `clear_dropped`.
- **Who calls what:** `decide`, `set_viewed`, `mark_sent`, `mark_read` and `clear_dropped` take no
  author: they are the host's, at the person's word, and no agent tool reaches them (step 7).
- **Tests:** the previous setup's cases (lines put in above, look-alike lines, a moved old side
  and its shift tables, an old side that is the same or appears, matching by text, a new file
  matched whole), and properties: a reading maps to itself; the map equals the reference; a line
  carried lands on a line with its own text, in order; a lying matcher never carries a line to
  another text; a hunk comment is outdated exactly when half its lines went; and no agent command
  changes or removes the person's comments, nor reuses an id. Unit tests cover identical hunks,
  snapshots older than a reading, the kept-readings limit, numbers near the last one, a comment
  on a removed line, and a new file once committed.

### Step 2: git and diffing

`crates/oso/src/review.rs` and its modules `git`, `batch`, `id`, `list`, `scope`, `index`,
`side`, `diff`, `read` and `work`, on the `[oso]` line of `guardrails/layers.txt` with
`project` and `walk`. `oso-platform::process` gained `Source { Closed, Piped }` and
`Spawn::stdin`, refused with a terminal, and `oso_core::project::Project` gained `identity`;
the author approved both as listed. `similar` was already a dependency of the tip crate
(ADR 0064), so no dependency changed. The author answered the plan's questions and those of
its reviews (a):

1. **Untracked files are listed through a copy of the index:** the index is copied, keeping
   its modification time, into a private `reviews/tmp/` under the state directory, then
   `git add -A -N --` marks the untracked files as to be added in the copy, which writes no
   file's contents into the repository, and `git diff --raw -z -M --no-abbrev OLD --` runs
   with that copy. The new side is then read from disk, as "Diffing" says, not from a
   snapshot tree. Copies are removed after each run, and those an earlier run left behind are
   swept when a review's thread starts, once they are an hour old. The index is copied only
   if it is a regular file, up to 128 MiB.
2. **Which scopes list untracked files:** uncommitted, session and branch. Unstaged stays the
   index against the tracked files, as git means it.
3. **No `--numstat`.** This changes "What git reports" and "Binary" above: the list is
   `--raw` alone, a file's line counts come from its hunks, and a side is binary only by a
   NUL in its first 8,000 bytes, whatever the repository's attributes say.
4. **`cat-file --batch`,** as written above. A blob past 8 MiB is not read: that process is
   killed and the next read starts another. A thread of its own reads the answers.
5. **Myers' diff** as `similar` gives it, with git's work limit, within 1 s per file. It
   recurses, needing up to half a MiB of stack at 200,000 lines, so the review's thread has a
   16 MiB stack. `RawMyers` was measured too: it gives up at the deadline on inputs Myers
   diffs in milliseconds.
6. **Bounds:** besides "Cost and limits", a request spends at most 5 s reading and diffing
   files, shown files first; files past it say so and are read by the next refresh. A review
   holds at most 64 MiB of sides and hunk lines; files past it show their sizes. Carrying a
   file's comments spends at most 1 s, and says when it was cut short.
7. **The environment** also passes `XDG_CONFIG_HOME` by name, so git finds the person's own
   configuration and ignore file when they moved it, and sets `GIT_NO_LAZY_FETCH=1`,
   `GIT_NO_REPLACE_OBJECTS=1`, and `GIT_CEILING_DIRECTORIES` to the root's parent. The
   baseline's run adds `LC_ALL=C`. This adds to "Running git and gh". A root whose parent's
   path holds the list separator (`:`, or `;` on Windows) cannot be a ceiling, so it is refused
   before git runs. On Windows, a path handed to git loses its verbatim `\\?\` prefix, which
   git cannot take.
8. **Trust by construction:** a review's thread starts only from a `TrustedRoot`, which only
   `Editor::project_trusted` gives, with the root's device and inode as the project was
   found. Before each request they are looked at again, and a root that is no longer that
   directory runs nothing. git never looks above the root, and a work tree whose top is not
   the root is refused. A `TrustedRoot`'s clones share a revocation: once revoked, the thread
   refuses every later request and stops the running one between files. Step 3 revokes the
   root of a review whose project is no longer trusted (`untrust-project`).
9. **The baseline** runs `git add -A --ignore-errors --`, so a file git cannot read is left
   out, and the log says at least how many, not which. It writes the untracked files'
   contents into the repository as unreferenced objects, as any `git add` does; leaving out
   files whose names may hold secrets is a follow-up.
10. **A merge commit** is read against its first parent. A commit whose parent a shallow
    clone lacks is refused.
11. **Carrying runs on the review's thread:** `Request::Carry` runs step 1's `Carry::run` with
    `similar` as the matcher and old blobs read through `cat-file`.
12. **No command yet:** `review-mark-baseline` and the menu come with step 3.
13. **No hook and no file system monitor run.** Every run adds `-c core.fsmonitor=false` and
    `-c core.hooksPath=` an empty private directory, `reviews/tmp/hooks/` (refused if it is not
    empty); git hands both to a git it starts in an embedded repository. Without that private
    directory no git runs. Clean filters still run, as `git add` and a diff of the work tree
    need them (Git LFS is one), so a trusted project's filter programs run in a review. This
    adds to "Running git and gh".
14. **No run enters an embedded repository,** which is a project of its own: diff runs add
    `--ignore-submodules=dirty`, which `.gitmodules` cannot override, and both adds leave out
    each submodule the index copy names (`git ls-files -s -z`, read for mode `160000`), as
    `:(exclude,top,literal)PATH` pathspecs on standard input. An embedded repository the index
    does not name yet is added as a submodule with nothing run inside it. So a submodule shows
    its commit, never its work tree's changes.
15. **A work tree file with more than one name is withheld,** judged on the file opened, as
    the agent channel refuses one (ADR 0085): another of its names may hold secrets.
16. **A conflicted file is listed once,** as conflicted, and neither side is read: git lists
    it again for a stage it compares, and that record is dropped.

What was built:

- **One thread per review,** `oso-review`, takes `Open`, `Refresh`, `Baseline` and `Carry`
  requests in order and hands reports to the event loop: the listing with its generation,
  each changed file's reading, then `Read`. Refreshes waiting one after another are answered
  as one; a newer request, or the reviewer's end, stops the running one between files, and
  the next reads the rest. A failure names its request. A request that panics reports a
  failure and starts afresh with the same scope.
- **Each run** is `git --no-pager -c core.quotePath=false` in the work tree's top; its output
  is read on threads of its own up to a limit per run, standard error up to 4 KiB, and a run
  past 10 s is killed and left, so a process git started that holds the output cannot hold
  the review. Revisions are checked, then resolved with
  `rev-parse --verify --quiet --end-of-options`; only ids go further. Each refresh resolves
  the scope again, as `HEAD` or a branch may have moved.
- **A reading** is a file's entry (paths, status, modes, ids) and its content: both sides and
  a `Shape`, or binary, too large, out of time, withheld (a name, or a name before a rename,
  that may hold secrets, or a work tree file with more than one name: never read),
  conflicted, a submodule, or unreadable. Its signature is the old
  blob and modes, and the new blob or, for a work tree file, its `FileStamp`, or a link's
  target. A refresh reads only files whose signature changed, the caller's shown files first,
  and lets go of files no longer listed. A file that could not be read, did not fit or ran out
  of time is read again next time.
- **Work tree files** are opened from the top a directory at a time, following no link, as
  the preview opens them; a link's side is its target's text. The top is the trusted root, so
  it is not judged again for the home directory as the preview's root is.
- **Tests** run git in temporary repositories through the process module: every scope, a root
  commit, an unborn branch, the baseline and a lost one, refreshing after `HEAD` moved, the
  shown files first, a stopped request, what a review holds, secrets (also by a rename's old
  name), binaries, attributes that would hide a change, large files and links, refused
  revisions, a root inside another repository, a root put in the trusted one's place, a
  revoked root, a root git cannot stop above, a merge commit, a shallow clone's oldest commit,
  a conflicted file, a file with a second name, planted hooks, monitors and an embedded
  repository's clean filter that must not run, carrying a comment across a moved old side,
  the thread's end, and that the person's index is left as it was. `cat-file`'s standard error
  goes nowhere, so a warning cannot end it.
- **The runner is shared:** ADR 0121's worktree jobs run git through `review/git.rs` too (now
  `git/run.rs`, ADR 0127 as built), on their own threads, with the same arguments, environment
  and bounds.

### Step 3: the unified view, part one

Step 3 lands in three PRs, as the author chose: the review buffer, its threads, the menu, the
motions, the faces and the `review` scenario first; comments and drafts second; jumping to the
source and refinement third. The author approved the plan's public items and answered its
questions (a) on 2026-11-13, and approved three changes while building:
`command::ArgSpec::TextOnPrefix`, text read only with a prefix argument;
`Editor::set_review_reading`; and, after the reviews, that putting a text in returns what it
replaced (below). What the first PR built:

- **A view thread per review,** `oso-review-view`, beside step 2's `oso-review`. It keeps each
  file's latest reading and lays out each file's section, again only for a file read again,
  then builds the whole text through `oso_core::load::Builder` and compares it with the text
  before. **This changes "The views": each text is rebuilt whole and compared, as the author
  chose (Q6 (a)), in place of splicing the sections that changed; step 4 keeps places by
  anchor.** The UI thread puts it in at O(1), carrying every cursor and window top through the
  span that changed, with no undo, as a file read again is put in. Texts go in in order, and
  wait while a prompt is open, as a reload does. The text is cut near 64 MiB: the limit is
  looked at before each file's section, so the section that passes it is laid out whole, and
  the files after it show their header and a note.
- **One text in flight:** the view builds the next text only once the UI put the last one in,
  gathering what it is told meanwhile, so a review waiting under a prompt holds one text, and
  each text is compared with the one the UI holds. When no file was read again and the listing
  and the lines under the title are the same, as after a `g` that found nothing new, nothing
  is laid out: the text is not swapped in, and the last rows and highlights, shared at O(1),
  go with it.
- **Freeing off the UI thread:** the text a new one replaces, and the rows and highlights it
  replaces, are freed on the app's freeing thread, as a 64 MiB text's highlights take
  milliseconds to drop. So `Editor::set_review_text(&mut self, ReviewId, Reloaded, Rows,
  Highlights) -> ReviewLeftover` and `Editor::set_review_paint(&mut self, ReviewId, Rows,
  Highlights) -> Result<ReviewLeftover, ReviewLeftover>` return what they replaced, or what
  they did not take, as the author approved; `ReviewLeftover` is opaque, cannot be built
  outside `oso-core`, and is only freed.
- **Every carry runs on the view thread in this part,** as no comment exists yet, and carrying
  a file with no comment to place is hashing alone. The second PR sends a file with comments
  to the review's own thread, which reads old sides. When applying a carry asks for another,
  it runs again only for the file's current reading; a newer reading has its own on the way.
- **One review per project and scope,** the session scope whatever its baseline, and a branch,
  commit or range by the revision given. Opening one that is open shows it in the selected
  window and reads it again; one revoked since starts over from a new root. A baseline is
  taken on a thread of its own, the latest `B`'s alone counting, and kept for the session;
  keeping it across restarts is step 6's. A baseline that comes while the menu is open starts
  `D`'s count.
- **The menu** is the fifth built-in menu, `review`, on `C-c a V` (ADR 0117), with a describe
  function, which knows each head by its keys; a test keeps its table in step with the menu's.
  In a review buffer it is the review's project's. Its heads:
  `D` session, `w` uncommitted, `u` unstaged, `s` staged, `b` branch, `c` commit, `r`
  range, and `B` to take a baseline, which keeps the menu open. **The heads `p` (a pull
  request) and `S` (the session comments go to) are left out, not hidden, until step 12 and
  ADR 0121's registry,** as the author agreed. `C-u b` names the branch's base; without it the
  base found is used: the branch's upstream, **unless it is the same branch on a remote
  (`origin/<branch>`), as the author chose,** else `origin/HEAD`'s branch, else `main` or
  `master`. The base is found again at each opening of the menu, as the branch may have
  changed, and `review-branch` with none known yet finds it first, on the counting threads,
  and then opens. `RET` takes the last scope reviewed, else uncommitted.
- **The menu's counts** come from at most two `oso-review-count` threads, listing as a review
  lists and reading no side, only for a trusted project, the session scope only with a
  baseline. Each opening is an epoch: a new one, or the menu closing, or the project no longer
  trusted, drops the counts waiting and stops those running between their runs of git. Each
  count's note keeps one width whatever it says, so a count coming in does not move the
  float; the branch's note grows by ` · <base>` once the base is found, which lays it out
  again once. A project with only `.jj` or `.hg` shows `?` counts, and a review of it fails
  with git's message.
- **A listing git cut short** says under the title that more files may not be listed.
- **The line under the menu's title** names the project and its root, the baseline's age as
  **"N min ago",** with no local time of day, as the author chose: oso has no helper for the
  local time, and ends "comments go to the kill ring until sending exists" (Q8). A project's
  name and a branch's base are cut to 80 characters on one line.
- **Commands,** each with its reach: `review-session`, `review-uncommitted`, `review-unstaged`,
  `review-staged`, `review-branch`, `review-commit`, `review-range`, `review-mark-baseline` and
  `review-refresh` are `Person`, as they run git, and `review-kill` as it destroys the
  person's comments that were not sent; `review-next-hunk`, `review-previous-hunk`,
  `review-next-file`, `review-previous-file` and `review-keys` are `Look`; `review-quit`, which
  only buries the buffer, is `Change`, as the plan had it. The motions take a count and move every cursor, by the
  buffer's rows, never by its text.
- **Keys in a review buffer:** `n`/`p` hunk, `N`/`P` file, `g` refresh, `q` bury, and `?`
  shows `*Review keys*`. The comment keys and `RET` come with the next two PRs.
- **Closing:** `C-x k` in a review buffer, and leaving oso, ask first while comments of the
  person's that were not sent would be lost. `C-x k` naming a review not shown shows it before
  it asks, so that `y` closes the review asked about.
- **The modeline** says how many agent comments are unread and, while a request reads,
  `reading n/m`.
- **A restricted project** gets no review: the commands and the menu's heads say "Reviewing
  runs git, which this project is not trusted to run: M-x trust-project", as "Restricted
  projects" has it.
- **A project no longer trusted** has its review's root revoked before any request is carried
  out: its thread runs no more git, and the review says `M-x trust-project, then g`. `g` once
  it is trusted again starts the review over from a new root. A baseline being taken and the
  menu's counts stop as well, between their runs of git, and a baseline that comes back is not
  used.
- **Display:** a path keeps to its row; a newline in it shows as `␤`, and a control character
  or a bidirectional mark is boxed and named in the modeline, as in any buffer. The title and
  each note are one line, a newline or carriage return in them a space.
- **Faces:** nine join the themes with their contrast rules: `diff.added`, `diff.removed`,
  `diff.refine-added`, `diff.refine-removed`, `diff.hunk-header`, `diff.file-header`,
  `review.comment-person`, `review.comment-agent` and `review.outdated`; `review.sent` and
  `review.decided` come with steps 12 and 5. Added and removed lines, headers and cards are
  bands drawn behind the text of the rows in view, as the current line's band is, and syntax
  fills; refined words are bands too, but not syntax fills, so text over them keeps the text
  colour. How syntax faces read over the bands is checked in step 9.
- **The `review` scenario** (`examples/perf/bench/review.rs`) reviews a repository of 57 files
  with some 5,000 lines changed: `review_open_first_screen_ms`, `review_open_whole_ms`,
  `review_key_p99_ms` (paced `n`, `p`, `N`, `P`) and `review_refresh_ms` (`g` after one file
  changed). It is recorded with no threshold yet; dev builds report each complete frame that
  shows a review's new text for it. A larger review, near the 64 MiB limit, is a follow-up.
- **Tests:** the sections' text and rows, the view thread, the menu's notes, the motions and
  the commands; text-grid snapshots of a review buffer (its bands marked, every note, paths
  that would pass for another row); the glue's choices; and an end-to-end flow that trusts a
  project, opens a review over the window's keys, moves, refreshes and quits.

### Step 3: the unified view, part two

The second PR adds comments, drafts and cards. The author approved its plan and its public items
on 2026-11-14, through the coordinator, and answered its questions Q-A to Q-F (a). What it built:

- **Public items:** `minibuffer::Kind::Draft`; `editor::DraftFor` (`Comment { path, anchor }`,
  `Reply { to }`, `Edit { comment }`); `Editor::open_draft(review, draft, text)`;
  `Editor::draft()`, the innermost prompt's draft; `Editor::kill_review_comment(review,
  comment)`; `Review::comments_on(path)`; `Carried::placed()`; and
  `Editor::set_review_file_behind(review, path, behind)` with `Editor::review_file_behind(review,
  path)`, approved on 2026-11-14 for a stale carry (below). A comment's text and path are
  shared (`Arc`) inside the model, so the copy of a file's comments the view thread gets costs a
  count per comment.
- **The draft is a prompt in the top float, as the author chose (Q3 (a)), in place of "a draft
  buffer in a float under the line".** It replaces too the Decision's "a draft is a buffer of its
  own ... if its line goes, it stays open and says it will be kept as outdated": review texts
  wait while the draft is open, so its line cannot go under it, and a target gone by the time it
  is kept, as a comment removed, leaves the draft open, saying that `C-g` keeps its text in the
  kill ring. Its label says what it is for:
  `Comment on <path> L42 (new)`, `Comment on <path> hunk 3`, `Reply to #7` or `Edit #7`, the
  path on one line, what the display map boxes shown as `?`, and cut at its left, with `…`, so
  that the label takes one row of the float as it opens and its file's name stays (the author,
  2026-12-20; first it was cut to 80 characters, and took up to three rows). Its text wraps, and
  its answer grows with it up to 10 rows, then scrolls
  (Q-D (a)); it is the only prompt whose window wraps. `RET` breaks a line, `C-c C-c` keeps it
  (`review-keep-draft`) and `C-g` drops it, copying a draft that holds text to the kill ring as
  an entry of its own, never appended to a kill before it, that goes to no OS clipboard, secret
  when a kill from the draft would be.
  A draft opens only when no prompt is open, and it keeps no history. Review texts wait while it
  is open, as under any prompt, so the line it is on cannot move under it. Keeping it refuses
  text over 64 KiB, and a draft turned secret, as a yank of a secret entry turns it, leaving it
  open (`C-g` then makes a secret entry of it); a target gone meanwhile, as a comment removed, or
  a comment the review refuses leaves it open too, saying why and that `C-g` keeps the text in
  the kill ring, so a draft's text never reaches the clipboard. Its rows are counted as its window's wrap breaks them, at
  most 10 read.
- **Keys:** `c` comments on a line, on a hunk's header, or replies on a card (Q15); `e` edits the
  person's own comment; `k` removes the person's own comment with its whole thread at once, with
  no question, putting the thread in the kill ring as text, each comment after its label line,
  `You  #7` or `Agent  #12` (Q-A (a)). The author answered two more on 2026-11-14, each (a):
  a thread an agent wrote in stays in oso's kill ring and never goes to the OS clipboard (Q-G),
  and the text is cut at 1 MiB, a last line saying `… N more comments not copied` (Q-H); `r` resolves the thread or opens it again; `a` folds every agent card to its label
  and first line; `{`/`}` move between comments, with a count, on every cursor. All but the
  motions are `Person`, so no agent channel command touches the person's comments (Q11). `a`
  is taken by folding here; accepting a hunk gets its key with step 5.
- **Cards** are rows of the review buffer's text, laid out on the view thread: every row starts
  with four spaces and a bar in its author's face; the label row says `You  #7` or `Agent  #12`,
  with `· new` while an agent's comment is unread; the text follows, one row per line of it,
  under the label; replies go two columns further in, at most three deep. What a row is comes
  from the rows alone, so an agent's text shaped like a label still stands after the agent's
  bar, indented as text. A line comment goes under its line, an old side's under its removed
  row, a hunk comment after the hunk's last line, and outdated comments above the first hunk,
  saying `· outdated, was L42 (new)`. A resolved thread folds to one row. A file's header counts
  its comments, the agent's and the unread. Cards hold their whole text (Q-B (a)) and count
  toward the text's 64 MiB; past it, cards show their label alone.
- **Carrying and refresh:** a file with no comments is carried on the view thread, as in part
  one; a file with comments on the review's own thread, which reads old sides, and the view keeps
  its last section until the result comes (Q-C (a)). **A carry is no newer request:** carries wait
  in a queue of their own, answered between the files of a running request and when nothing
  runs, so a file's comments never stop a refresh. Before each, the root is checked as before a
  request, and a newer request stops a run of them, the rest answered between its files, or
  failed if the root was revoked, which carries them on the view thread instead. A carry that
  panics is answered as failed, and its time is not taken from the request's. Its 1 s limit is
  its own run, counted from when it starts, not its wait in the queue. The result is applied as the text that shows
  it goes in, so the model's reading of a file is always the one on screen.
- **A stale carry is caught:** with two readings of a file in flight, as texts held under a
  prompt across two refreshes, the newer one's carry may be taken before the older one is
  applied, and then changes nothing as its text goes in. The file then waits as "being read
  again": the host marks it behind (`Editor::set_review_file_behind`) and carries it again from
  the model as it is now, and the mark goes when a later text's carry makes the model's reading
  the one shown, when the file leaves the listing, or when the review closes. Meanwhile `c`,
  `e` and `C-c C-c` refuse on it, saying `This file is being read again: try in a moment`, the
  draft staying open, so that no comment is placed by another reading's lines.
- **A file that leaves the listing** with comments is taken out of the model, its comments
  outdated, and stays under the listed files as `no longer changed  <path>` with its cards
  (Q-E (a)), or with its count alone if a reading of it was withheld or a name it had in the
  review may hold secrets (ADR 0044), read or not. A listing cut short, at
  10,000 files or by git's output, tells nothing of the files it left out: one with comments
  stays in the model and on screen as it was, after the listed files.
- **Read:** an agent comment is marked read once its label and every row of its text shown were
  in the selected window after the person's own input, a key, typed text or the wheel (Q7 (a));
  its label then loses `· new`. What the agent channel brings into view is not read, and the
  rows are looked at only when the view or its text changed since. None is read while agent
  cards fold, or while the text shown was built folded, nor one whose label shows alone, past
  the text's room or in a resolved thread.
- **Closing** counts an open draft as a comment of the person's not sent.
- A withheld file has no line rows, so it takes no comment, and keeps its note (Q13); showing
  it on `RET` gets its own PR, as the author chose in part three (Q6).

### Step 3: the unified view, part three

The third PR adds jumping to the source and refinement. The author approved its plan on
2026-11-18, through the coordinator, and answered its questions Q1 to Q7 (a): refinement always
on with no key (Q1); the source in another window, as Emacs's `diff-goto-source`, split below
when there is none (Q2); in the two panes, `RET` takes its pane's side (Q3); a commit's, a
range's and a pull request's new side not checked out here open read-only (Q4); the line always
counted on the review's thread (Q5); showing a withheld file in the review left to its own PR
(Q6); and no public item but the request, which step 1 had added already (Q7). While building,
the author approved one more item (Q-H (a)): `Editor::set_internal_reloaded`. What it built:

- **Public items:** `Editor::set_internal_reloaded(&mut self, BufferId, Reloaded) ->
  ReviewLeftover`, beside the other setters of internal buffers' text: a text built off the UI
  thread put in at O(1), replacing the buffer's whole text whatever it was compared with, as a
  side shown read-only is put in. A review's buffers, whose rows say what each line is,
  `*Messages*` and the list of copies take nothing, the text handed back. `ReviewRequest::Visit` was there since step 1 and is now carried out. No agent
  tool: `review-visit` is `Person`.
- **`RET`** (`review-visit`, `Person`, as it opens files and makes a buffer of a side) asks the
  host for the row at the primary cursor: a line of either side goes to itself, a hunk's header
  to its first line, a file's header or note to the file's first line, a comment to the line or
  hunk it is on and an outdated one to the file's first line. The title and a filler row go
  nowhere: "Nothing to visit here". `?` lists it.
- **Where it lands:** in a review of the work tree (session, uncommitted, unstaged, branch, and a
  pull request checked out here) and of the index, whose file is the work tree's, the work
  tree's file, at the line carried. An old side's line is first taken across the reading's
  hunks to where it was removed. **The line is carried on the review's thread (Q5),** in place
  of the Decision's "on a worker for a file over 1 MiB": it waits with the carries, answered
  between the files of a running request, and diffs the reading's new side, which the reading
  holds, against the text now, the open buffer's handed in at O(1) or the work tree's file read
  as a reading reads it, from the top a directory at a time, following no link, and not read
  with more than one name. Each side is at most 8 MiB and 200,000 lines, diffed within 1 s; past
  either, the line is the one the review read, and the echo area says why. A line changed since
  goes to the start of what replaced it, and says so. A link, or a file with more than one name,
  opens nothing from the review. Only the latest jump waits: one asked while another waits takes
  its place. **The file is then loaded as the agent channel loads one,** refused with a second
  name, as a hard link swapped in after the thread looked gives, and a link swapped in is judged
  by where it leads (ADR 0044).
- **Read-only sides (Q4):** `C-u RET` shows the old side and `M-RET` (`review-visit-side`,
  `Person`) the line's own side, read-only. `RET` in a review whose new side is a commit (a
  commit's, a range's, or a pull request's whose head is not checked out here) goes to the
  checkout's file, and shows the new side only when the checkout has no such file. A side shows
  as the review read it in an internal buffer `*old: <path> · <scope>*` or `*new: …*`, of the
  path's mode (an old side's from its old path), found again by path and side, at the line, its
  name's bidirectional and invisible characters escaped. The syntax worker highlights it while a
  window shows it, within a buffer's limits and while font-lock is on. No language server gets
  it. Its text is built on the review's thread with the loader's decoder, so
  invalid bytes show as `\xNN`, and put in with `set_internal_reloaded`; the text it replaces is
  freed off the UI thread. A review keeps the side buffers a window shows and the one asked for:
  the others go at each new side, and those no window shows go with the review.
- **The window (Q2, Q3):** the next tiled window in the tree's order that shows none of the
  review's buffers, its panes and its files pane included, else one split below the selected
  window, which a pane's split puts outside its pair, so the panes stay.
- **Only the latest jump counts,** and only while the window it was asked in is still selected,
  shows the review and holds nothing that waits on the review, as a prompt or a search: an
  answer that comes after the person moved on is dropped. Trust, and whether the file's open
  buffer may hold secrets, are looked at again when the answer comes. A file read again whose text has not gone in yet waits, as a comment does: "This
  file is being read again: try in a moment".
- **Secrets (Q6):** a file whose name, or a name it had, may hold secrets opens nothing from the
  review, its side nor its file: "This file may hold secrets, so the review opens nothing of
  it: C-x C-f opens it". No side is shown either while the file's open buffer may hold secrets,
  as the agent channel may read a buffer of oso's own.
- **Other files:** one the review shows no text of, as too large or binary, opens at its first
  line, in a review of commits the checkout's file, as "too large to show: `RET` opens it" says,
  once the review's thread found it a regular file of one name, reached through no link; a submodule
  and a deleted file open nothing, and `C-u RET` on an added one says it has no old side.
- **Refinement (Q1)** is always on. The review's thread refines each file's hunks as it reads
  them, each hunk one change block, within 50 ms a file and the request's own budget, and the
  reading holds the spans, counted in the 64 MiB a review holds of sides and hunks (a file past
  it shows plain), so laying a section out again for its comments refines nothing. The unified
  text and both panes mark them after the line's sign, by the bytes the buffer holds, decoding
  each line once, and each span marked counts 12 bytes against the review's text limit with the
  text. The frame draws them as part one built it.
- **Tests:** refinement of a reading's hunks, its deadline, and the spans in a section and in each
  pane, invalid bytes counted as the buffer holds them; text-grid snapshots now showing the
  refined words; lines carried through texts put in, taken out and changed, the deadline and the
  line limit, the open buffer's text and the work tree's file with no link followed nor a file of
  two names, and a property that a line kept lands on its own text; lines taken across a
  reading's hunks; which scopes open the file; side buffers' names; the window chosen, split or
  taken; `RET` and `C-u RET` on each kind of row, in the unified text and in both panes, the
  title and a filler row going nowhere; jumps waiting aside, the latest alone;
  `set_internal_reloaded`, and the buffers it refuses; and an end-to-end flow in which `RET` on
  a new line opens the file in another window at the line carried through an unsaved edit above
  it, `C-u RET` on the removed line shows the old side read-only at its line, and `RET` in the
  old pane goes to where the line was removed, in a window outside the pair.

### Step 4: refresh while the agent edits

The author approved the plan and answered its questions (a) on 2026-11-17, through the
coordinator: looks on the review's thread (Q-A), a turn's end marking the review stale (Q-B), the
nearest line that stayed, the upper one on a tie (Q-C), ` · changed` in `review.decided`'s face
(Q-D), and no looks while hidden (Q-E). What it built:

- **Public items:** `Carried::line_now(side, number)`, where a line of the reading before is in
  the new one, or the nearest line of it that stayed within 1,000 lines, the upper one on a tie
  (step 1's item 6), and `Carried::maps_from()`, the reading that map is from;
  `Editor::set_review_text` and `set_review_panes` take `editor::LineMoves`, the host's map of
  where each line of a side of a file went; `Review::take_released()` (step 1's item 15);
  `Review::changed(path, hunk)` and `Review::seen(path, hunk)`; `Carry::unseen()`.
- **What marks a review stale:**
  - a look, `Request::Look`, on the review's own thread, waiting aside as carries and stages
    do, looks waiting being one and answered when nothing else waits, so it never stops a
    refresh, and a refresh asked stops it between files. It opens each reviewed work tree file
    as a reading does, reading nothing, and compares its stamp; every second look it lists the
    scope again and compares the listing, for files that came or went, the index or `HEAD`. The
    host asks one each second while a window shows the review and oso's window is not hidden,
    and at once when a window shows it again, oso's window shows again or gains the focus. A
    look that fails tells nothing; the next `g` says why;
  - a save in oso of a file under the review's root;
  - an agent session under the review's root ending a turn, from the session tracker (ADR 0121).
- **Debounced:** a refresh starts 200 ms after the last mark, or 1 s after the first. One runs at
  a time: marks during it make one more once it ends, whether it read every file, was stopped or
  failed. Marks that settle are taken even when the refresh cannot start, so nothing comes due
  again at once. A review no window shows makes no looks; a mark waits until a window shows it
  again, and then refreshes it. A review whose project is no longer trusted, or whose thread
  ended, takes no mark and makes no look: the person's `g` starts it over.
- **Places by anchor:** before a new text goes in, each window's cursors, marks and first row are
  kept as places, a line of a side or the row of a header, a note or a card, by step 11's
  `Rows::place`; after, the selections are made again from them, so that two cursors the text
  change put on one offset keep their own lines. A line goes where the carry of its file moves
  it, to the nearest line that stayed for one that went; one the new text does not show, or one
  with nothing near, goes to the nearest row its side shows, and a row the text no longer holds
  to its file's header. A cursor keeps its column. A file the text holds with no carry did not
  change, and its lines stay; a carry made from another reading than the one shown, as when
  texts waited under a prompt, is not followed. A window with more than 256 selections keeps
  those the text change carried. The panes keep theirs the same way, and follow their cursors.
- **The carry** now always snapshots the file's current reading, for the map from it and to tell
  which hunks of the new reading are new: a hunk of the new reading with no hunk of its text in
  the one before, the k-th of one text to the k-th, is marked changed. A review's first
  readings mark none; once every file of a listing was read, a file's first reading marks
  every hunk, as a file new to the listing, or one that left it and came back, was not seen
  (`Carry::unseen`, the author's choice on 2026-11-17). A carry made on the
  view's thread, for a file with no comment to place, now matches the lines both readings put
  in within 100 ms, reading no old side: a file whose old side moved keeps no line there, and
  its windows go to the nearest row shown.
- **` · changed`** shows on such a hunk's header, after its decision and viewed words, until the
  person's own input moves their cursor into the hunk in the text that was in front of them: a
  cursor a refresh or the agent put there, a text put in after their key, or a file whose rows
  the model lags marks nothing. It is no mark of theirs: one that goes is no decision dropped,
  and the progress does not count it.
- **Readings let go** by the model are given back after each carry is applied and after files
  leave the listing, and freed off the UI thread.
- **Costs:** a look's stamps cost one open per reviewed work tree file per second on the
  review's thread; its listing, a git run each 2 s, an index copy and `git add -A -N` for a
  scope with untracked files. Putting in a text costs, per window, its selections (at most 256)
  and its first row: each an O(1) lookup of its file, a line map lookup, and for a line that
  went up to 2,000 more, then the file's runs.
- **Not built here:** the files pane keeping its selection and filter is step 6's, with the pane
  (built in its second PR).
- **Tests:** a line followed to the new reading and to the nearest that stayed, by a carry made
  on the view's thread too; hunks new since the reading before marked changed until seen, and
  none dropped with them; every hunk of a file new to a review already seen; what the model lets go given back once; cursors kept on their lines
  across a new text by the host's map, two inside the span the text change rewrote among them;
  the nearest row of a side; the refresher's debounce, one refresh at a time however it ends,
  a refresh that cannot start, a hidden review and looks on a fake clock; looks against a
  temporary repository, nothing said while nothing moved, an edit found at once, a new file by
  the listing; and an end-to-end flow that edits a file under an open review, presses no key,
  and finds the new hunk said changed and the cursor still on its line.

### Step 5: decisions

The author approved the plan's public items and answered its questions (a) on 2026-11-17,
through the coordinator:

- **Q-A:** `A` accepts, as `a` folds agent cards since step 3b. **This changes "Keys":** `a`
  is not accept.
- **Q-B:** accept and reject refuse outside the work tree's scopes: a commit's, a branch's or a
  range's review says so.
- **Q-C:** reject asks y/n when the file's buffer holds unsaved edits, as it saves the whole
  buffer.
- **Q-D:** a file reject opened stays open, unshown, so its undo is in the buffer too.
- **Q-E:** accept and reject refuse an added, deleted, renamed or binary file, saying why.
- **Q-F:** decisions are words on the headers, and progress is in the header. **As amended** (the
  author, 2026-12-20): a done hunk's header starts with `✓` too, in the added lines' green when
  accepted and quiet when only viewed, and its lines have no bands and no marked words, so that what
  is left to do is what has colour behind it. Its signs, line numbers and syntax colours stay, so no
  text gets harder to read. In the two panes, which show no header, the current hunk keeps its
  bands, done or not, and the header says what was decided.
- **Q-G:** a hunk that leaves the review by its own decision is not counted as changed.

What it built:

- **Public items:** `ReviewRequest::Accept`, `Reject` and `Undo`, as planned, and
  `ReviewRequest::Viewed`, as `v` goes to the host too, which keeps the undo list beside the
  patches it applied; `Review::progress()`, counted as marks change so that a modeline asks at
  O(1); `Editor::start_save_of(buffer)`, as `start_save` saves only the selected window's
  buffer, which leaves the agreement to save over another buffer's changed file alone;
  `Buffer::changed_on_disk()`, crate-private before; `syntax::Highlight::Decided` and
  `oso_render::Face::ReviewDecided` (`review.decided`). Opening the file unshown needed no
  item: the host's own visit makes the buffer, and only shows it when asked to.
- **Accept** stages on the review's own thread, a `Stage` waiting beside carries, so it stops no
  refresh, answered once the running request ends and before any other waiting, so that
  refreshes while the agent edits never starve it; each is answered by its ticket however it
  ends, and at most 16 wait. The run is the runner's, killed past its limit. The patch is built from the hunks and the
  old side's blob the reading names, with up to 3 of its lines around each hunk, hunks whose
  context meets in one fragment, a path git would quote quoted; each hunk's removed lines are
  checked to be the old side's where it says first. It goes to `git -c
  apply.ignoreWhitespace=no apply --cached --whitespace=nowarn -` on standard input, as the git
  status stages, and git places it by its context in an index holding other staged hunks, or
  refuses it. **This changes "Accept stages exactly the hunk shown": no `--unidiff-zero`,** as
  a hunk with no context is placed by its numbers alone. In the staged scope, `x` unstages the
  same way with `-R`, and `A` says it is staged already.
- **Reject** finds the file's open buffer, or opens it unshown, and once it has loaded and no
  save of it runs:
  - checks it is the very file the review read: its real place, links followed, is the
    project's root joined with the path, so no link, of the file or a directory on the way,
    leads elsewhere; no buffer that may hold secrets; and no file changed on disk since it was
    read; a link's entry is refused outright;
  - checks each hunk's new lines, and up to 3 lines around it by the reading's new side, are
    where the reading put them, so a hunk that only deletes is placed too;
  - replaces them with the old lines as one edit, which undoes as one step, and saves it with
    `start_save_of`, started at once as the person's.

  The command asks first while the buffer holds unsaved edits, finding it as the host does.
  A hunk moved since says "that hunk changed; look again", and nothing changes. The save
  cleans up as any does: a missing final newline goes in, and trailing white space on the
  lines put back goes while the cleanup is on.
- **Viewed** sets the model's mark, or clears it when every hunk at point has it.
- **Undo** (`u`) takes back the review's last decision, of at most 1,000 kept and 64 MiB of
  patches: the same patch the other way, the reverse edit checked the same way, put back where
  the revert left the old lines, or the viewed marks it set cleared. It refuses while a decision
  is under way, and a failed undo keeps its decision to undo again. No decision starts while
  another is under way.
- **Hunks are named** by the model's reading they were picked in and their index, shared; once
  the model holds a newer reading each is found again by its text, the k-th of one text to the
  k-th. `A` on a file header leaves out hunks accepted already.
- **Marks:** a hunk's header says `  · accepted` or `  · viewed`, a file's header
  `  · 1/2 decided`, in `review.decided`, and a note says how many decisions dropped as their
  hunks changed, until the person decides on the file again. They show only on the reading the
  model's marks are of, in the unified text and in both panes, and are told again with every
  reading of a file that has any. A hunk staged where the scope stops showing it, unstaged, or
  reverted loses its whole mark, so it leaves uncounted (Q-G): a rejected hunk always leaves,
  so no header says "rejected". The header says `2 done · 1 viewed` (see "Progress").
- **Reach:** every decision key is `Person`; no agent tool decides.
- **Tests:** the patch's context, counts, fragments, last line and quoting, and a hunk that
  moved; against a temporary repository, a hunk staged by its context below one staged before,
  refused once in, and unstaged with the same patch; a reject's edits for a changed, a put-in
  and a taken-out hunk, several at once, undone, and refused where the lines moved; what each
  key asks for and where it refuses; progress; the marks on the headers and their drop; and an
  end-to-end flow that views, accepts, undoes, refuses a new file, rejects with unsaved edits
  after the question, and undoes the reject.

### Step 6: the files pane, the filter and persistence

Step 6 lands in two PRs, as the author chose: persistence first, then the files pane and the
filter. The author approved the plan's public items and answered its questions (a) on
2026-11-17, through the coordinator:

- **Q-A:** in the files pane, `RET` shows the file in the review and selects it, `SPC` shows it
  and stays, with `n`/`p`, `/`, `g`, `s` or `q` and `?`; decisions are made in the review only.
- **Q-B:** the files pane is 40 columns wide, resized as any window.
- **Q-C:** the filter's words, separated by spaces, must all match, and no `!word` may, each by
  a file's path or its comments' text, case-insensitive unless the word holds an upper-case letter.
- **Q-D:** the filter applies on `RET`.
- **Q-E:** a saved review keeps its readings' lines whole, within its 16 MiB; past them the
  largest readings go first, and their comments come back outdated. **This changes step 1's
  item 3.**
- **Q-F:** a file whose name or open buffer may hold secrets keeps only its comments' places
  and texts, and they come back outdated.
- **Q-G:** leaving oso and `C-x k` no longer ask about unsent comments once the saved review
  holds them, and ask as before when it could not be written.
- **Q-H:** a restart opens again the reviews its windows showed, the project's trust checked
  first; the windows left over, a pair's second and the files pane's, are closed and made
  again by the review's own layout, so no `pair_windows` (step 10's item 7).
- **Q-I:** a fresh start opens no review by itself: opening the same scope, or
  `review-resume`, brings a saved one back.
- **Q-J:** the first readings of a review brought back mark no hunk ` · changed`.
- **Q-K:** `review-forget` removes a saved review at once, besides the 30-day sweep and the cap.
- **Q-L:** two instances with one review open: the last write wins.

What the first PR built:

- **The model's part** (`oso_core::review::saved`): `Review::save` gives a `Saved`, plain data
  of the files whose current reading holds a mark or a comment, or a dropped count, each as a
  `SavedFile` (path, reading, each hunk's decision and viewed mark, dropped count), and every
  comment as a `SavedComment` with every state, its id as a number, and the reading its anchor
  is in, all by reference. `Review::restore` builds a review back from one, checked whole, and
  refuses with `RestoreError` what no review saves: too many comments, a text too long, an id
  used twice or not below the next, a reply whose parent is missing, newer or on another file,
  an anchor its reading does not show, a comment not outdated off its file's current reading,
  a file twice, or marks not as many as the hunks. A restored review holds the saved readings
  as its current ones, so its first refresh carries them as any refresh does, and that first
  carry marks no hunk changed (Q-J). The person's comments come back read, and a file keeps at
  most 16 earlier readings, its newest comments'.
- **Public items, besides those planned,** approved on 2026-11-17: `SavedComment`'s id and
  parent are numbers, so nothing outside a review makes a `CommentId`; `MAX_KEPT_LINE` is gone
  (Q-E); `Review::revision`, a count of its changes, so that the host saves only when it
  changed; `Editor::take_closed_review`, the model of a review closed, so that its last changes
  are saved and it is freed off the UI thread; `Editor::review_kept` and `set_review_kept`, as
  the commands see only the editor; `ReviewRequest::Resume` and `Forget`.
- **The file** (`review/saved.rs`) is JSON Lines: a header (the version, the root, the scope
  with its revisions as given and the session's baseline, when it was opened, and the counts
  `review-resume` shows), what the view keeps (the layout chosen, agent cards folded, the
  cursor's place), each reading once, each file's marks, each comment. Paths and lines are
  strings when UTF-8, else hex. Its name is a 128-bit FNV of the root and the scope, the same
  for every session baseline; the header is checked against what was asked as it is read, so a
  name that comes out the same reads nothing. A pull request's scope (step 12b) is saved by its
  number, as the others are: `review-resume` and a restart open it again, running `gh` and its
  fetch as opening one does (the author's choice, 2026-11-18). Past 16 MiB the largest readings
  are left out first, and a review whose comments alone pass it is not written. Read back, a
  line this does not write is left out, with the replies to a comment left out.
- **The store** (`app/reviews/store.rs`) is one thread, `oso-review-store`, started after the
  first event, which sweeps reviews not opened for 30 days and past the 256 opened last, reads
  through `sessions::record`'s checks (a private directory, a regular file of this user's with
  one name, at most 16 MiB), and writes through a `.part` of mode `0600`. Only names of 32 hex
  digits and `.review` are read, written or removed. Counting reviews after a write reads only
  the directory's names, and headers only past 256.
- **Opening** (`app/reviews/keep.rs`): a new review asks the store for its saved file, and its
  own thread is asked to open only once that came back, so its model goes in before any reading.
  A file that could not be read is never written over: the review says so and names
  `review-forget`. Restored, the layout and the agent fold come back, and the cursor goes back to
  its line, else the next line of its side in its file, else the file's row, once a text shows
  that file, in each window whose cursor is still at the top.
- **Saving:** a second after the last change, at most five after the first, by the model's
  revision and the view's choices; at close from the model the editor hands back; and before
  oso goes or restarts, with the sessions and recent files, within the same second. What may
  hold secrets is withheld as the review message withholds it: by name, or by an open buffer
  that may hold secrets or is withheld from agents.
- **Q-G as built:** `C-x k` closes a kept review with no question, saying "1 unsent comment
  kept; review-resume brings them back"; it and leaving oso ask about an open draft, and about
  comments not sent of a review whose write failed, as before.
- **`review-resume` and `review-forget`** (`Person`) complete over the saved reviews, opened last
  first, each `SCOPE ROOT` with its comments, those not sent and its age. Resume opens only a
  project oso already knows, as no buffer of it means no project (the author accepted the
  limit): it says to open a file of it first. A session review resumed with no baseline in this
  run compares with the saved one.
- **A restart (Q-H):** the state gains an optional `reviews`, each a root, a scope and the
  windows that showed it (`carry/reviews.rs`), an entry this does not write being left out,
  never refusing the restart. `export-state` saves the reviews first, and waits for them only
  when it handed one over. The new instance opens
  each in the first of its windows once a buffer's project has that root and is trusted, within
  30 s, closing the others, which the review's layout makes again. Until then the windows show
  what was behind the review.
- **The performance harness** gives each instance a state directory of its own, as the
  end-to-end flows do, so that a benchmark never writes the person's saved reviews; the `review`
  scenario adds `review_resume_first_screen_ms`, a review with 20 comments closed and opened
  again, recorded with no threshold.
- **Answering the reviews** (security, architecture and performance, 2026-11-17):
  - A review's own thread opens at once; what it reports waits until the saved review was
    read and put in, so reading the file and git's listing run together.
  - `Review::revision` counts only changes of what a save holds: a reading of a file with no
    comment or mark, and a hunk seen, count nothing. The store writes nothing when a review's
    bytes, its header's date aside, are those it wrote last.
  - What may hold secrets is judged on the store's thread, each path once, by name, by the name
    before a rename, and by every buffer seen to hold secrets or to be withheld from agents
    while a review was open in this run, not only at the save.
  - Each write goes through a part of its own, `NAME.PID.N.part`; parts an hour old are swept.
    The store keeps the list in memory after reading the directory once, when it is first
    idle, so neither the sweep nor a list stands before a read as oso starts. A header's date
    is that of the last write, and the sweep goes by it; one dated past 30 days ahead goes
    too.
  - A file whose header names another review is never written over. A saved file whose lines
    were left out says so as it comes back.
  - A comment saved on another reading than its file's current one comes back outdated and is
    carried from it, so no whole reading is compared to place it. `next_id` and the dropped
    counts are bounded, and a saved reading holds at most 200,000 lines a side.
  - A closed review's write that fails says how many of the person's comments were lost; a
    review whose store ended is no longer kept, and asks.
  - `encode` serializes each line once and stops as soon as the comments alone pass 16 MiB.
  - The cursor goes back by `Rows::line_of`, a new public item: O(1) for the file, then its
    runs.
  - `review-resume` candidates are unique, two of one text told apart by their files' names,
    and a pick that matches more than one is refused.
  - A resumed or restarted session review compares with its own saved baseline, and the
    project's baseline in this run is left as it is: `open_scope` opens a scope as it was kept.
  - The restart's `reviews` are written by `carry::export`, from the same windows as the state's,
    at most 64, and left out when they would not fit.
- **Tests:** the file's round trip, secrets (no line of such a file in the bytes), the limit,
  non-UTF-8 bytes, lines left out, the header and names; the store against a private
  directory (modes, a second name, a link, too large, a name not a saved review's, the sweep,
  the cap, the thread's order); when a change is saved; scopes back; the commands; and two
  end-to-end flows, a comment kept across `C-x k` and across a restart.

What the second PR built (the files pane and the filter). The author approved its public items
and answers on 2026-11-17, through the coordinator, each the recommended one:

- **Public items:** `oso_core::review::Filter` (`new`, `text`, `matches`); `Editor::review_filter`
  and `set_review_filter`; `review_files`, `set_review_files` (it takes `Highlights`, as
  `set_review_text` does), `show_review_files`, `hide_review_files`, and `review_files_rows`, added
  as the pane's commands were built; `buffer::Mode::ReviewFiles`; and, for the reviews' answer
  below, `Outcome::Answered`'s and `Invocation`'s `secret` flags (`Ctx::answer_secret`). The
  pane's state is the editor's (`oso_core::editor` `reviews/files.rs`), beside its review's,
  not the model's as "Crates and layers" first put it. The pane's rows are a
  `review::Rows`: a title section, then one section a file holding its header alone, so that a
  text put in keeps each window's row by its file's path. The tree splits a window, or a whole
  pair, at its left, and gives a window's cells back to the one at its right, crate-private
  (`frame/splits/aside.rs`).
- **The filter (Q-C, Q-D):** its words, cut at 1 KiB and at most 32, must each match a file's
  path, its path before a rename, or a comment's text, case-insensitive unless the word holds an
  upper-case letter; each is a literal `regex`, so matching folds and allocates nothing. A
  file's comments are matched only once its reading is known and not withheld: a file that may
  hold secrets, one not read yet and one gone are matched by their paths alone, so that whether
  one hides never tells of words the review does not show. The view thread judges it once a
  text is built and lays out neither the text nor the panes for the files it hides; the title
  says "3 of 57 files hidden by "x" · / to change". `/` (`review-filter`, `Person`: what hides is
  the person's choice of what to read) opens holding the filter, `M-p` giving back an empty
  prompt, and an empty answer shows every file; an answer from a prompt that may hold secrets,
  as a yank of a secret kill turns it, is refused, as the filter is quoted and saved. The title
  quotes its words one space apart. A cursor on a file the filter now hides goes to
  the header of the file shown at its line.
- **The pane (Q-A, Q-B):** `s` in the review shows the pane 40 columns wide at the left of the
  review's area, a pair's whole, and selects it; `s` or `q` in it closes it, its columns going
  back to the review. Each row is the file's status letter, `+n −m` padded to the widest, its
  comments as the person's·the agent's, `!` when one is outdated, `•` while an agent's is unread,
  `✓` when every hunk is decided or viewed and `◐` when some are, then its path, cut from the
  left so that its name stays; its title is "57 files · / to filter", or the filter's note. The
  view thread builds its text while a window shows it, at the pane's width, and the UI puts it
  in at O(1). `n`/`p` walk its files, `SPC` puts the file's header at the top of each window
  showing the review, `RET` selects the first too, `g` reads the files again and `?` lists its
  keys; nothing is decided from it. After a command its cursor follows the review's file, never
  from the pane and never while a buffer may hold secrets; it closes once no window shows it or
  its review.
- **Answering the reviews** (security, architecture and performance, 2026-11-17):
  - Each file keeps its verdict and what it was judged by, its comments by address, so a text
    built judges again only the files that changed, or all once the filter did; the build
    loops read each file's own verdict, with no set of paths.
  - Each pane row is kept until what it shows changed, and no text is sent while no row nor
    the title changed. A path is cut by display clusters from its end, reading at most 4 bytes
    a cell of it, so a long path, or one of tabs, costs the pane's width.
  - The pane is named as a pane of the pair is, `*review: … · files*`, so the editor parses no
    name of the host's; its first text puts its cursor on the review's file; hiding lays out
    once, and the pane's sync does not start again inside its own layout; a review closed
    beneath a prompt closes its pane's windows once the prompt ends.
  - `RET` and `SPC` move no place out of a pane, or into a review, that may hold secrets
    (ADR 0044). The send echo judges what the filter hides from the filter the editor holds,
    not from the text built last. The tree's split before a window is `Node::split`'s.
- **Saving:** the saved view keeps the filter and whether the pane shows, both optional as a
  file saved before reads; a review brought back sets its filter and shows its pane again at
  the left of the window showing it, selecting nothing, and a restart's state lists a review's
  windows before its pane's, which it closes (Q-H). The send echo adds "; N on files the filter
  hides".
- **Tests:** the filter's words; the tree's left split; the pane shown, its text put in, hidden,
  dropped and following; the view's filter and the pane's text; the commands and keys, the
  prompt's prefill through the dispatcher; the saved view read before and after; and an
  end-to-end flow, the pane and the filter across a restart.

### Step 6c: leaving files out

The author asked that the person can leave files out of view, and answered the plan's
questions (a) on 2026-12-14, through the coordinator, each the recommended one:

- **Q1:** `h` in the files pane hides the file at point, or shows it again; not in the review.
- **Q2:** `H` in the pane (`review-files-show-all`) shows every file hidden by hand again.
- **Q3:** `RET` and `SPC` on a hidden file's row refuse, saying "PATH is hidden · h shows it".
- **Q4:** a hidden file's row stays in the pane, dimmed, `⊘` where `✓` and `◐` go.
- **Q5:** the files hidden are saved with the review, as the filter is.
- **Q6:** a word after a `!` leaves out the files it matches; there is no escape for a
  leading `!`.

What it built:

- **The filter:** a word starting with `!`, as `!test`, leaves out the files it matches, by
  path, path before a rename or comment text, with the same smart case on what follows the
  `!`; a bare `!` is no word, and counts toward no limit. A filter of such words alone shows
  every file they do not match. A second `!` is a literal one. The title quotes the words as
  typed. `Filter::matches` keeps its signature, so the view and the send echo judge as before.
- **Hiding by hand:** `review-files-hide` (`h`) and `review-files-show-all` (`H`) are
  `Person`, as `review-filter` is: what hides is the person's choice of what to read. The set
  is an `oso_core::review::Hidden` beside the filter in the editor, at most 4096 paths and
  256 KiB of them; a hide past that is refused. A clone is O(1), and so is telling whether the
  view was told the set already. The view leaves a hidden file out of the review and its
  panes, as it does a file the filter hides, so `n`, `p`, `N`, `P`, `{` and `}` skip it; the
  files pane lists it, dimmed, so that it can be shown again, and leaves out what the filter
  hides. A file that leaves the listing stays in the set.
- **The titles:** each file counts once, one hidden by hand as such: "2 of 57 files hidden
  by hand · h in the files pane shows them", or with a filter "5 of 57 files hidden: 3 by
  "x", 2 by hand · / to change". The pane's title is "57 files · 2 hidden · / to filter"
  while no filter is set.
- **Saving:** the saved view gains an optional `hidden`, the paths as strings, or hex when
  not UTF-8, written only while a file is hidden; a path not read is left out alone, and the
  limits hold as they do for hiding. The send echo says "; N on hidden files" of comments on
  files the filter or the person hides.
- **Public items:** `oso_core::review::Hidden` (`new`, `contains`, `toggle`, `len`,
  `is_empty`, `iter`); `Editor::review_hidden` and `set_review_hidden`.
- **Tests:** the filter's `!` words, against a plain reading of the rule; the set's limits;
  the view's text, panes, titles and pane rows with files hidden, alone and with the filter;
  the commands and keys; the saved view read back.

### Step 8: documents no buffer owns

The author approved the plan's API and its nine answers, each the recommended one (2026-11-13,
through the coordinator).

- **The API** is three methods of `oso_syntax::Scheduler<Key>` and one enum (and `Doomed`,
  below). The key stays generic, and the tip crate keeps buffers and documents apart with a key
  of its own (step 9):
  - `open(key, language, verdict, text, shown) -> Result<(), Refused>` opens a text that never
    changes, to parse and highlight whole, `shown` first. It is O(1), and nothing is parsed or
    freed in it. A key that has a slot is replaced, as a job in a new language replaces one. A
    refused open also closes a document open under the key, so a refresh refused as secret
    leaves nothing of the old text running.
  - `show(key, shown)` says what windows show of an open document. `close(key)` drops a
    document at once, as `drop_buffer` drops a buffer: what waited never runs, and a slice
    running on it gives back nothing. Both leave a buffer's key alone, and a job sent for a
    document's key replaces it with a buffer.
  - `Refused` is `MayHoldSecrets`, `TooLarge` (past ADR 0111's 2 MiB) or `Full`. `Full` is the
    one to try again once another document has closed.
  - Reports are `Report<Key>`, with epoch 0 and revision 0, since the text never changes. So a
    report of an earlier text under the same key looks the same as one of the new text, and the
    caller opens each text under a key it never used before (step 9).
- **Secrets:** `open` takes the source's `Verdict` and refuses anything but `Ordinary`, the
  same test `Buffer::is_secret` makes. So a text not judged yet, or whose path could not be
  resolved, is refused too, as a buffer not judged yet is. No tree, timing or highlight exists
  for such a text. The caller judges the source: every path a review side names (the old and the
  new path of a rename), or `Buffer::verdict` for a buffer's snapshot. Once a source turns
  secret, the caller closes the document. A slice already running on it ends, as a dropped
  buffer's does, and gives back nothing. Judging a path from outside `oso-core` needs a public
  form of `secret::judge`, left to step 3 or 9 (`open-questions.md`); settled in step 9 as `Buffer::judge_name`.
- **One lane for documents:** a document, shown or not, runs only in the lane that background
  buffers use, which one thread at a time has. So a shown buffer always has a thread, even
  while a slice on crafted text runs long. In that lane, shown documents go first, then
  background buffers, then documents not shown. Among documents, one that holds a tree goes
  before one that has none, and a paused document keeps its place in the queue rather than
  going to the back, so that a started tree finishes and is freed.
- **Bounds:** at most 1024 documents are open. Each slot holds a rope handle and the shown
  ranges, and every checkout scans the slots under the lock the UI thread takes: with 1023
  documents and 16 buffers open, a checkout and its give-back cost about 5 µs together, and an
  open and a close about 0.8 µs (release, the author's Mac). At most 4 documents hold a tree at
  once, and a document that would start a fifth waits for one to finish or close.
- **A shown document waiting for room** (the author's choice after the review, Q10 (a)): while
  a shown document cannot start because 4 hold a tree, hidden documents that hold one go before
  background buffers, so that one finishes and makes room. Under the plain order, the shown
  side would wait behind every background buffer, for as long as they had work. Not taken:
  letting up to 2 shown documents pass the cap, and keeping the plain order as a known limit.
- **A checkout whose slot went** (closed, replaced or dropped while a thread has it) still holds
  the lane, and its tree still counts, until it is given back, a slice that panicked too.
  Otherwise the next document could take the second thread while that slice runs, and a fifth
  tree could start.
- **A checkout keeps the lane it was taken in** (the coordinator's review): a background buffer
  that a window shows during its slice still holds the lane until it is given back, as a shown
  buffer whose window went already did (ADR 0111, step 4a). Before, it let a document take the
  second thread meanwhile.
- **What is freed goes to a thread** (the author's choice after the coordinator's review,
  Q11 (a)): `Scheduler::take_doomed` returns `Doomed` (new, public: an opaque value with
  `is_empty`, which frees what it holds when dropped), not `Vec<Document>`. It holds the
  documents, and the text that waited in a slot that went: closed, replaced, refused or failed
  before it started. The schedule may have held such a text alone, and freeing 2 MiB of it
  takes about 55 µs (release, the author's Mac), so it is not freed under the lock. The pool's
  `open` keeps an O(1) copy of the text, so a refused text is freed after the lock too. Not
  taken: a second method for the texts beside `take_doomed`, and freeing them under the lock
  as a known limit.
- **A finished document gives its tree to the list to free** when it is done, and a thread
  frees it with nothing locked. Its slot stays until `close`, holding no document, text or
  shown ranges. The caller keeps the highlights from the last report.
- **The tip crate's pool is generic over its key** (`Pool<Key>`, `Orders<Key>`), with
  `open`, `show` and `close`, which lock only for the schedule's bookkeeping. The app keeps
  `Pool<BufferId>`, so nothing opens a document until step 9. Until then, the three methods
  are expected to be dead code outside tests. The code is in `oso-syntax`'s private module
  `worker/unowned.rs`.
- **What step 9 takes on:**
  - a key never used before for each text;
  - closing a document whose source turns secret;
  - not opening again a text whose document failed or was lost;
  - calling `show` only when what windows show changed, since each call wakes the threads;
  - opening many sides in one turn under one lock, or spread over turns;
  - measuring the 500 ms "whole" budget with documents on one lane.
- **Tests:**
  - Refusals: every verdict that is withheld, the size limit and the open cap.
  - A refused open closes what was open under the key.
  - The count of open documents through every way a slot goes.
  - A checkout whose document closed keeps the lane and its tree until it is given back, or
    until its panic is reported.
  - A background buffer shown during its slice keeps the lane.
  - The text of a document that never started goes to `Doomed` when it is closed, replaced,
    refused or replaced by a job.
  - Highlights equal a fresh document's.
  - A finished document frees its tree and keeps an empty slot.
  - Closing before, during and after a slice.
  - The lane, its order (a document that holds a tree before one that waited longer) and the
    tree cap, and a shown document waiting for room letting a started one finish first.
  - Nothing is made or freed where documents open, show or close.
  - In the tip crate, two real threads: a crafted document that fails as too slow, beside a
    shown buffer that is highlighted first, and a second document that waits for it.

### Step 9: highlighting the sides, part one

Step 9 lands in two PRs, as the author chose: the documents, the projection onto the unified
view, the secrets item, the bound and the band colours first; the two panes' paint and reusing an
open buffer's highlights second. The author answered the plan's questions Q-A to Q-J (a) on
2026-11-17, through the coordinator, and approved its public items, one of them changed while
building (below). What the first PR built:

- **Public items:** `oso_syntax::Report::done`, true on a document no buffer owns' last report,
  which comes even when nothing changed since the one before, so that its caller can close it
  (a buffer's too since part two, below); and `Buffer::judge_name(&Path) -> Verdict`, the verdict on a
  path by its name alone, beside `Buffer::name_may_hold_secrets`. **The plan named it
  `oso_core::secret::judge_name`; the author chose an associated function of `Buffer` instead
  (2026-11-17), as `secret` is a private module and a public one would need an ADR of its own.**
  `Editor::set_review_panes_paint` comes with the second PR.
- **Keys:** the syntax threads know a text by `SyntaxKey`, a buffer or a review's side
  (`Side(ReviewId, n)`), the number one the review's view gives each text it opens, never twice.
  The pool hands out `Documents`, a handle that opens, shows and closes documents from any
  thread. A side's report is handed on by the UI to its review's view in O(1).
- **On the view thread** (`review/view/highlight.rs`): each side of a text reading is opened
  as a document, its text decoded as the loader decodes a file, with no display map (O(n), at
  most 2 MiB, never on the UI thread), in the language of the path it was read from, the old
  path for the old side, and with the verdict on every path the reading names
  (`Entry::verdict`, the same check the review's thread makes before it reads, built on
  `git::path_verdict` and `Buffer::judge_name`). A side of a file that may hold secrets, past
  2 MiB, or in no language with a grammar is never opened, nor one of a file the text cut
  short, whose section shows no line. At most 8 documents are open at once, the files on
  screen first, then the review's order; a full schedule stops the opening until a document
  closes. Each is closed once done, failed or lost, when a new text replaces it, as soon as
  the file shows a new reading, when its file leaves the review, all of them when highlighting
  is turned off, and when the view ends, as its review closes.
- **Reports:** the UI hands each on to its review's view in O(1), or frees it off the UI thread
  if the review has closed. Reports that come together count only the latest of each key, as
  each is a whole snapshot. **Until a side is highlighted whole, only its lines on screen are
  projected;** once it is, every line the review shows of it. What the windows show is told
  only when it changed, and changes no text.
- **Known by its blob (Q-I):** an old side is known by its blob, so a new reading of the same
  blob keeps its runs at once and opens nothing, unless it shows a line they lack. **A new side
  is known by its reading,** as one read from the work tree may differ from the blob git
  named.
- **Projection** (`review/view/project.rs`): each line of a side the review shows takes its
  side's runs, cut to its text, over its text in the section, after its sign, which keeps its
  diff face. Each section records where each line of a side shows its text as it is laid out
  (`Slot`), and its runs are merged with its sides' in one pass, so a text laid out costs its
  runs, and a paint one replace a section. A side's first line skips a BOM, which the
  document's text leaves out; CR LF and invalid bytes count as the section counts them.
  **Plain text (Q-A):** once a side is highlighted whole, its text that is nothing in
  particular is drawn in the text's colour; until then it keeps its line's diff face, so a
  partial report never shows text plain that later turns coloured. A line whose side has no
  runs, or none yet, keeps its diff face.
- **A paint lays out nothing:** when only the sides' runs changed, the view lays them over the
  sections they touch in its last highlights, which share all but those, and sends no text;
  the UI puts it in through `set_review_paint` at O(1). One text or paint is in flight at a
  time, as before.
- **The bound (Q-F):** the runs and lines held over the review's lines count toward
  2,000,000, about what one 2 MiB buffer holds. Past it, a file on screen takes the room of
  the files farthest from it in the review's order, whose documents close too; a side that
  still does not fit keeps none and is not opened again until other files show, so that a
  screen past the budget is parsed once, not over and over. A file off screen keeps none and
  is opened again once it shows.
- **Failures (Q-H):** a side that took too long or was lost stays in its diff face while the
  review is open; one refused for a line over 16 KiB (ADR 0147) is tried again with its next
  text, as that costs one scan.
- **The files on screen:** after each event, the host tells each review's view the byte ranges
  its windows show of the review buffer, only when they changed, and the view finds their rows,
  at most 1024 lines a range, and tells each open document the runs of its lines that show, at
  most 8 a side.
- **The bands (Q-B):** syntax faces, and plain text, are now checked at 7:1 on the added and
  removed bands, as on the current line's. To meet it, dark's added band went from `#13291c` to
  `#0f2016`, and light's removed band from `#fbe4e6` to `#ffe5ee`, a little pinker than the
  plan's `#fce8ea` to stay 0.05 OKLab from the added band; the author approved both from
  screenshots on 2026-11-17. Under the words refinement marks, text keeps the text's
  colour, as built in step 3, since a syntax face is only 3.6:1 there in dark.
- **The `review` scenario** adds `review_highlight_first_screen_ms`, from `C-c a V w` to the
  first frame whose sides on screen are highlighted, `review_highlight_whole_ms`, to the first
  whose every side is, and `review_put_in_max_ms`, the UI thread's longest time putting in a
  text or a paint; recorded with no threshold, as the others. Dev builds report both with each
  frame that shows a review's text, the first only once the screen is known and some side on
  it is highlighted.
- **Tests:** the projection (each line's runs, never merged across lines, a BOM, CR LF and
  invalid bytes, lines past the end, partial and whole sides, a line with no runs, a short
  side, a section's runs around its slots) and a side's decoding against the loader's; the
  view with a stand-in highlighter (what opens, with which verdict and key, and what never
  does: a secret name, a secret old path of a rename, no language, past 2 MiB, a file the text
  cut short; a report's runs in a paint with no text; a partial report on screen only; the
  cap, the files on screen first, a done side letting the next open; a full schedule asking
  once a batch; the same old blob kept and a new text reopened; failures; a side past the
  budget parsed once until other files show; a withheld reading closing at once; a stale
  report dropped; what windows show changing no text; turning highlighting off and on; a file
  that leaves; the view dropped closing everything); the scheduler's last report done with
  nothing new; the theme's pairs; the scene drawing a review line's syntax over its band and
  the text's colour under refined words; and an end-to-end flow in which a review's sides are
  highlighted and `global-font-lock-mode` turns that off and on.

### Step 9: highlighting the sides, part two

The second PR brings the two panes' paint and an open buffer's highlights. The author chose, on
2026-11-17 through the coordinator, that `Report::done` say a buffer is highlighted whole too
(option (a) of three: not, and keep parsing the side; or leave the reuse out). What it built:

- **Public items:** `Editor::set_review_panes_paint(id, old, new)`, each pane's rows and
  highlights for texts that did not change, put in at O(1), refused whole, changing nothing,
  when the review has no panes or either pane's rows do not cover its lines or its highlights
  its text. **`Report::done` is now true for a buffer too,** once for each revision its whole
  text is highlighted at, forced as a document's last report is, even with nothing new since
  the report before; the field and its type are unchanged.
- **The panes:** each pane's sections take their file's sides' runs as the unified text's do,
  merged in one pass, and a paint of both panes goes with the unified one when only runs
  changed and the panes are built and not laid out anew.
- **An open buffer (Q-C, Q-D):** after each report a buffer takes, and for every open buffer
  when a review's highlighting turns on, the UI offers each such review's view an O(1) copy of
  the buffer's text and highlights, its path under the review's top as git names it
  (`git::name_of`, which the git status's withheld paths now use too), its revision, its
  language, and whether it is highlighted whole in the worker's current start of it, at that
  revision: the glue keeps the epoch and revision of each buffer's done report, so a mode set
  again or highlighting turned off and on at the same revision is not whole until its own.
  Never a buffer that may hold secrets, whose highlights it does not show. The view keeps the
  latest of each path, only those of the review's files once it lists them and none while
  highlighting is off, and tries them with the next batch, so that offers that come together
  cost one comparison; again when the file shows a new reading or comes on screen, so that runs
  the budget dropped come back. It compares the buffer's text with the new side's, decoded as
  the loader decodes it and its BOM left out, once a revision: O(1) when the buffer is shorter
  than the side's bytes or more than three times longer, as after most edits, else O(n) on the
  view thread, with a decoded copy only for a side with invalid bytes. While they are the
  same, each try takes the buffer's runs as the new side's: every line the review shows of it
  once the buffer's are whole, which closes the side's document or keeps it from opening, else
  those on screen, the side's document still parsing. Never while highlighting is off, for a
  file the text cut short, past 2 MiB, or from a buffer in another language than the side's
  path says. A buffer edited since its reading is another text, so the side's own document is
  used.
- **The bands** stay as part one set them: the author approved them from screenshots.
- **Tests:** the editor's pane paint and its refusals; the view's panes taking the runs as
  laid out and as a paint, and no paint with nothing changed; a buffer's whole runs taken and
  the side's document closed, another text or another language not taken; a buffer not whole
  colouring the lines on screen once the file shows, and a new reading trying the buffer kept
  again; nothing kept or taken while highlighting is off, and none for a withheld reading; the
  comparison of a buffer's text and a side's; a buffer's done report once a revision, and not
  again for a shown change; the glue's whole mark, gone with an edit and with a new start at
  the same revision; a buffer offered only when ordinary and under the top; a path as git
  names it; and the end-to-end flow showing the new pane highlighted after `|`.

### Step 10: a pair of windows that scroll together

A pair is two tiled windows whose buffer lines line up by a row map their owner gives, closed and
resized together, in ADR 0112's tree. It is generic: nothing in it knows of a review, whose
two-pane view and filler rows come in step 11. The author approved the public items as listed
in the plan, and answered its questions (a), on 2026-11-13:

1. **The row map is a type,** `window::RowMap`: aligned runs of lines, `(first's line, second's
   line, lines)`, in order and apart on both sides (`RowMap::new`, refused with `BadRowMap`), or
   every line the same line (`RowMap::same`), which a review's filler rows give. `second_of` and
   `first_of` find a line on the other side by halving the runs. A line only one side has goes
   line by line into the other side's gap, its last line taking the rest, or to the line after
   the run before it when the other side has none there.
2. **It maps buffer lines,** display rows before any wrap, so each window wraps at its own width
   and the map stays true.
3. **The other window's cursor follows.** After every command (`Editor::follow_cursor`), when
   the selected window is in a pair and moved since its windows were last in step, the other
   window's top goes to the start of the line aligned with the selected one's top, its left
   column with the selected one's, and its primary cursor, alone, to the line aligned with the
   selected one's cursor, at the same display column clamped to that line, with the selected
   one's goal kept. Then it scrolls as little as shows its cursor, which a window a row shorter
   or wrapped narrower may need. When the other window's top is on the aligned line already, it
   stays, so a long wrapped line keeps the rows it shows. Not while a prompt is open, as ADR
   0112's windows follow: a pair made, turned or given a map beneath a prompt moves in step
   after the first command once it closes.
   The wheel (`scroll_view`) moves the other window's view with the one it turns, and its
   cursors into that view as the wheel moves any window's, but those of the window beneath a
   prompt and of one with a preedit; sideways (`scroll_view_sideways`), its left column alone.
   **Nothing moves in step while either window shows a buffer that may hold secrets,** checked
   at each step as a verdict can change after pairing, so no position in one is carried into a
   window the dev socket and the agent channel describe (ADR 0044, ADR 0079).
4. **A pair resizes as one,** its windows kept the same, as one child of the run around it,
   which `balance-windows` balances with the rest.
5. **`C-x 2` and `C-x 3` in either window split the pair's area:** the new window goes below or
   at the right of the whole pair, outside it.
6. **Showing another buffer in either window breaks the pair,** whatever shows it (`C-x b`,
   killing its buffer, a restart's `show_in`): both windows stay, as windows of their own, merged
   into the run around them when it runs their way.
7. **The handoff stays at version 4.** A pair goes over as two windows of their own in the same
   cells, and its owner pairs as it opens once more: it shows one side, then calls
   `pair_window`. What becomes of the windows left over when a review is restored is step 6's
   to decide; pairing two windows that exist already would need a new public item, such as
   `pair_windows`, for the author's approval then (the coordinator's call, 2026-11-13).
8. **A frame too small for every window hides both windows of a pair together,** never the
   selected window's pair. This holds but where the area could keep no window otherwise: in an
   area smaller than both windows need (a frame of one row, say), one window of the pair shows
   alone, as a run's first does, since an area always keeps a window: the selected window
   when the pair holds it, and otherwise the first.

What was built:

- **`Editor::pair_window(way, buffer, map)`** splits the selected tiled window into a pair, the
  new window at the right or below showing `buffer`, and refuses with `NoPair`: `TooSmall`
  where a split would be, `Paired` for a window in a pair already, `NoBuffer`. The selected
  window stays selected and leads at once. `pair_of` names the other window, `set_row_map`
  gives a new map and moves the windows in step from the selected one, or the first,
  `turn_pair` lays a pair side by side or stacked (`TooSmall` where either window would be
  smaller than a split leaves), and `unpair(keep)` closes the other window, `keep` taking the
  pair's cells, and its selection if the other had it.
- **`C-x 0` in either window deletes both,** and selects the window selected most recently
  before them; a pair that is the whole frame stays, as the only window does. `C-x 1` keeps
  both. `C-x o` and `windmove` go through them as through any window.
- **The tree** (`frame::Splits`) marks a pair's run, crate-private. A pair is never merged into
  a run of its way, so a pair side by side sits in a run side by side as one child. Nothing in
  `frame` is public for it. A pair is a level of the tree of its own, so a layout that holds
  pairs reaches the handoff's 16 levels (`Tiling::MAX_DEPTH`), past which a restart waits, a
  level sooner than the same windows unpaired would.
- **Beneath a prompt, a pair holding the window beneath stays:** `unpair` returns false and
  `delete_window` is refused, as for the sole window, so that what the prompt acts on keeps its
  window and buffer. The window commands refuse inside a prompt anyway (ADR 0112); this keeps
  the API from moving a prompt's window for any other caller.
- **No change to the app:** the host calls `follow_cursor` and the wheel's methods as before,
  and draws each window as before, so no end-to-end flow changed in this step.
- **Cost:** a command's end looks the pair up among the pairs, and a window that did not move
  since leads nothing. Moving in step is two lookups in the map, a seek for each line and one
  view set, and the other window's rows are shaped again only when its view moved. A map is
  built where its owner builds it, off the UI thread for a large one, as `RowMap::new` checks
  every run; giving one to the editor moves it. In a release build, over two texts of 1 GB and
  a map of a million runs, the end of a command costs microseconds more with a pair, and so
  does a character on a 10 MB line both windows wrap.
- **Tests:** the tree's property test also pairs, turns, breaks and unpairs, and checks that a
  pair shows together and shares its cells; the map's runs map exactly and back, and keep lines
  in order; on the editor, moving, scrolling a screen, isearch, the wheel up, down and
  sideways, a prompt and a preedit, a short line and the end of the text, a wrapped window,
  closing, splitting, breaking, unpairing, turning, the handoff, and a buffer that may hold
  secrets in either window, from the start or later; and a property test that, whatever is
  done to the windows, the editor's pairs are the tree's and show what they were paired with.
  Two ignored tests time moving in step in a release build: over two texts of 1 GB and a map
  of a million runs, and on a 10 MB line both windows wrap.


### Step 11: the two-pane view, part one

Step 11 lands in two PRs, as the author chose: the two panes and `|` first, then the automatic
layout by the area's width, with its end-to-end flow and numbers. The author answered the plan's
questions (a) on 2026-11-17, through the coordinator, and approved its public items:

- **Q-A:** a card goes in the pane of its side, under its line; a hunk's or an outdated one in the
  new pane. The other pane holds filler rows as tall.
- **Q-B:** the panes are built only while some area shows them or is about to.
- **Q-C:** each window or pair showing a review is an area of its own; `|` sets the choice for
  the whole review.
- **Q-D:** `|` fixes unified or two panes, not which way they go, which follows the width.
- **Q-E:** the 160 and 150 columns count the area's whole width in cells, its gutters and
  dividers too, so each pane's text has somewhat less than 80.
- **Q-F:** a pane's lines keep the `-` or `+` the unified text gives them.
- **Q-G:** a switch to the panes selects the pane of the cursor's side, the new one for a header,
  a note or a card of both; an agent comment is read in either window of the selected pair.
- **Q-H:** filler rows take a face of their own, `diff.filler`.

What the first PR built:

- **Public items:** `RowKind::Filler`; `Editor::review_rows_of(buffer)`, the rows of a review
  buffer or of a pane, which every command and the frame now ask; `Editor::review_panes(id)`;
  `Editor::set_review_panes(id, old, new)`, each a text, its rows and its highlights, refused
  whole when the two have not as many lines; `Editor::show_review_panes(window, way)` and
  `Editor::show_review_unified(window)`; `Editor::review_areas(out)` with `ReviewArea` (window,
  review, columns, layout) and `ReviewLayout { Unified, Panes(Way) }`. Three more follow from
  them, which the author approved on 2026-11-17, keeping the filler band's colours as built: the
  person's choice, held by the
  editor beside each review as `a`'s fold is, `editor::ReviewChoice { Auto, Unified, Panes }`
  with `Editor::review_choice(id)` and `Editor::choose_review_layout(id, choice)`;
  `ReviewCells::fillers`; and `oso_render::Face::DiffFiller`.
- **The panes' texts** are laid out on the review's view thread, file by file, in step:
  headers, notes and hunks' headers in both; a hunk's removed and added lines paired in order,
  as refinement pairs them; each line's cards under it in its own pane; filler rows padding the
  shorter side after each row and each run of cards, so that both texts have as many lines and
  their map is `RowMap::same`. A file's panes are kept beside its section and laid out again
  only when it is. The text is cut at the same file in both panes, by both panes' bytes
  together, so that the two hold about what the unified text does. The view builds them while
  told `Tell::Panes(true)`, the first text after each such word holding them whatever else
  changed; told `Tell::Panes(false)`, it drops them and what they were laid out from. A pane's
  text always goes to the UI whole, compared with the one before, and a pane buffer made anew
  takes it whole.
- **Two more buffers a review,** `*review: <scope> <project> · old*` and `· new*`, internal,
  read-only and truncating, made by the first panes' texts the host puts in, as it switches the
  review's areas to them in the same step, and dropped after a command once no window shows
  either, their rows freed off the UI thread with the review's next leftover. A restart treats
  them as it treats the review buffer: their windows go back to what they showed before, as
  reviews are not restored before step 6.
  `review_of` maps them to their review, so every review key works in them, and `C-x k` in one
  asks about the whole review. `q` in a pane shows the review unified again first, so it buries
  the pair as one window.
- **A switch** carries the primary cursor, each window's top and its left column by place: a
  line of a side, or the same row of a file's header, a hunk's header, a note or a card, which a
  pane may not hold, as an old side's card is only in the old pane; then the file's header. A
  filler row is placed by the other pane's row beside it. The cursor keeps its column, as the
  sign is kept. To the panes, the old pane takes the window and the new one is paired at its
  right or below it; the pane of the cursor's side is selected if the window was. A switch is
  refused, changing nothing, where a split would be, and waits while a review's texts would.
  **No place crosses a switch while the review buffer or a pane may hold secrets,** as a yank
  of a secret kill into isearch turns one: the windows start at the top, so no position in one
  reaches a window the dev socket and the agent channel describe (ADR 0044).
- **Motion skips filler rows:** after each command, a cursor of the selected pane on one moves
  on the way the primary cursor went since the last command, or back when nothing lies that
  way, at its goal column, past the whole run of filler rows at once. `c`, `e`, `k` and `r` refuse on one: "Nothing to comment on here".
- **`|`** (`review-toggle-panes`, `Change`) turns the review's choice between two panes and
  unified; while it is automatic, the area pressed in says which way. The host tells the view
  to build the panes while they are chosen and an area that can hold them shows the review,
  asks for them again once if the editor dropped them meanwhile, and switches each area as their
  texts go in: side by side in an area of 160 columns or more, else stacked, until part two
  judges the width. An area too small for two panes says so once, stays unified until its width
  changes, and has no panes built for it. `Auto`, the default, shows the review unified until
  part two.
- **Read marks** count both windows of the selected pair, but one the frame has no room for.
- **Faces:** `diff.filler`, a faint neutral band in each built-in theme, checked to stand apart
  from the text's background; provisional, as the other bands are, until the author picks from
  screenshots.
- **Tests:** the panes' layout and their line numbers after a card or a filler; every row of a
  pane but a filler found in the unified text; a reading with no text; the panes' texts built
  only while asked for; a withheld file's panes, and the limit cutting both at the same file; on
  the editor, putting them in and refusing unequal ones, both ways of switching from a line of
  each side, a card, a header and a filler row, the areas, filler rows skipped both ways and a
  run of a million passed at once, a switch too small, no place carried from or into a buffer
  that may hold secrets, panes made again taking their text whole, and the panes dropped; `|`, `c` on a filler row and `q`
  in a pane; and an end-to-end flow that turns a review into two panes and back.

### Step 11: the two-pane view, part two

The second PR judges the width, as Q6's choice has it, and brings `C-u |`. What it built:

- **The judge** (`app/reviews/judge.rs`) keeps each area's width by its window, and judges what
  the area wants only when it first shows, when the review's choice changes, and when its width
  changed and then stayed the same for 100 ms; scrolling, moving and refreshing change no width,
  so they are never judged. A width settling sets the event loop's wake, and the wake judges
  what settled, so a drag that stops is judged without another event. What was judged stays
  until the next judgment. An area is its window and the review it shows: a window that shows
  another review is judged anew. An area that refused two panes, too small for them, is tried
  again only once a new width is judged, so a drag neither retries it nor turns the panes'
  building on and off before it settles.
- **The rules:** while automatic, an area turns side by side at 160 columns or more and unified
  below 150, and between the two keeps what it shows. With two panes chosen, they go side by
  side at 160 or more and stacked below 150, and between the two keep their way (Q-D). Unified
  chosen is unified.
- While automatic in an area of 160 columns or more, a pane left alone, as when the other
  window shows another buffer, is paired again: there the rule shows two panes, and `|` is the
  way to one stream.
- **`C-u |`** sets the review's choice back to automatic, `ReviewChoice::Auto`, which every
  review starts with, and says so.
- **The host** builds a review's panes while an area of it wants them, as judged, and did not
  refuse them at its width, and switches or turns each area to what it wants.
- **The `review` scenario** adds `review_panes_switch_ms`, from `|` to the first frame showing
  the panes, and `review_panes_key_p99_ms`, the paced hunk and file keys in a pane; recorded
  with no threshold, as the others.
- **Tests:** the judge on a clock of its own (the 160 and 150 rules both ways, a drag across
  the lines judged once where it rests, nothing judged again at the same width, a choice
  judged at once); `C-u |`; and the end-to-end flow turning to two panes and back by the width.
  The end-to-end window is 99 columns wide and cannot be resized over the socket, so side by
  side by the width is left to a check by hand.

### Step 12a: sending comments to the session

Step 12 lands in two PRs, as the author chose (Q1): sending first, pull requests through `gh`
second. The author approved the plan's public items and answered its questions (a) on
2026-11-17, through the coordinator, and approved one more item while building
(`ArgSpec::ListedOnPrefix`). What the first PR built:

- **Public items:** `Mode::ReviewMessage`; `ReviewRequest::{Send(ReviewId), MessageSend {
  buffer, to }, MessageDrop { buffer }}`; `command::ArgSpec::ListedOnPrefix { list, prompt,
  history }`, one of a host's lists read only with a prefix argument, as `TextOnPrefix` reads
  text; and the face `review.sent`, as `Highlight::Sent` and `oso_render`'s `Face::ReviewSent`.
  The plan's `Editor::mark_review_sent` was not needed: the host marks through `Review::mark_sent`.
- **`C-c C-c` in a review (`review-send`, `Person`)** gathers the person's comments and replies
  that were not sent, outdated ones included, leaving out every comment in a thread the person
  resolved (Q3), in the order the review buffer shows their labels, then those it does not show
  (past the text's limit) by file and id. The message is composed on the UI thread from the
  model alone, as a reading's shape holds its hunks' lines, and is bounded at 256 KiB, the
  limit of ADR 0121's sends: the comments past it stay unsent, and the echo area says how many.
- **The message** begins with the Decision's line and `Scope: uncommitted, in oso.`, then, per
  comment, `## PATH  L42 (new)` (a hunk comment as the lines it spans, `L40-L48 (new)`, or
  `(old)` for a hunk that only removes), the hunk in a `diff` fence one backtick longer than any
  run in it, `In reply to the agent's #12: FIRST LINE` for a reply, and `Comment: TEXT`. A hunk
  of more than 60 lines is cut to the 30 around the comment (a hunk comment's first 30), saying
  how many were left out above and below; a line is cut at 500 characters. An outdated comment
  goes as `## PATH  (outdated, was L42 (new))` with no hunk (Q4), and a file whose name may hold
  secrets with its place and `(The file may hold secrets: its lines are not sent.)`. Paths and
  the replied-to comment's first line, at most 200 characters, are escaped as git's text is
  shown, so a name cannot start a line that reads as another comment's.
- **`*review message*`** opens in the selected window in `ReviewMessage` mode, and the echo area
  names the session it goes to. It is the person's to change: the agent channel reads it but
  every `Change` command is refused in it, as in a commit's message (Q7). One message waits at a
  time; `C-c C-c` in a review while it is open shows it again.
- **There, `C-c C-c` (`review-message-send`, `Person`)** pastes the buffer's text through ADR
  0121's `send_to_session`, the one delivery path, as the person's bracketed paste, not
  submitted, and shows the session. The session is the one the person picked for the review
  while it runs, else the hosted session that runs in the review's root, the one shown last
  first (Q5). **`C-u C-c C-c`** reads one by completion over `session-send`'s list, and the
  review keeps it, in memory, until the review closes or the session is gone. **`C-c C-k`
  (`review-message-drop`) drops the message and shows its review again, in place of the
  Decision's `C-g`,** which stays
  `keyboard-quit` in a buffer the person types in, as in a commit's and a pull request's
  message (Q2).
- **A paste refused** (the session asks for permission or another answer, is not judged yet,
  reads a password, or holds a full-screen view) leaves the message open and every comment
  unsent, saying why (Q6). **With no session, the message stays too, and nothing goes to the
  kill ring, in place of the Decision's "the message goes to the kill ring":** the message may
  hold an agent's words, which ADR 0074 keeps off the OS clipboard (Q-G), and a terminal runs
  where the kill ring stood in for one. The echo area names `C-u C-c C-c` and the keys that start
  a session.
- **The message's header says whom it goes to,** `to NAME`, `to no session yet`, or that the space's
  orchestrator is not running, in place of the encoding, for as long as it waits: the echo area said
  it once, as the message opened (the author, 2026-12-20). It is worked out again as the sessions
  change, by what `C-c C-c` would pick then, and nothing about sending changes.
- **Marking sent (Q8):** once pasted, the comments the message was made from are marked sent
  if the review still holds each saying what it said when the message was made, whatever the
  person changed in the message. A comment edited to other words or removed meanwhile stays
  unsent, and the echo area counts both. The buffer is then killed.
- **Sent cards are dimmed:** a sent comment's bar, label and text are drawn in `review.sent`,
  the outdated note's slate on the comments' band, its contrast checked as a label's against
  the band; an edit draws it in the person's face again. The face is picked in one place for
  every view of a card.
- **The menu's line under its title** no longer ends with "comments go to the kill ring until
  sending exists", and names no session: the menu reads the editor alone, and the session is
  named when the message opens and once it is pasted. **The head `S`, the session comments go
  to, is not built:** `C-u C-c C-c` picks it (Q5).
- **The Deliver seam is no trait:** the message goes through `send_to_session` alone, ADR
  0121's one delivery path, as a trait with one implementation would add nothing. Which comments
  go, and in what order, is decided in the tip crate (`app/reviews/send.rs`), as the order is
  the review buffer's rows'.
- **Secrets, and what a paste makes of a line:** a file whose open buffer may hold secrets
  (secret, or withheld from agents) sends its place alone too, as the git status judges one; a
  message that a yank of a secret entry turned secret is not sent, saying so. A hunk's line has
  its control characters but tabs, and the line and paragraph separators, escaped as `\u{d}`,
  since a paste makes a lone `\r` a line break that the preview did not show.
- **Marking sent (Q8), as built:** a comment counts as unchanged while its text is the one the
  message was made from, compared as text: an edit back to the same words changes nothing the
  message holds.
- **Tests:** the message's text, its places, fences, cuts, outdated and secret files, replies,
  escaped paths and its size, with a property that no line of a hunk closes its fence or becomes
  several once pasted; the order
  of the gathered comments and what is left out; which comments count as unchanged; the
  commands, their requests and refusals; `ListedOnPrefix` from keys, with `C-u` and from the
  agent channel; the agent refused in a message; sent cards' faces; and an end-to-end flow with
  a fake session that shows, drops, edits and sends a message, then finds nothing more to send.

### Step 12b: pull requests through `gh`

The second PR of step 12 (Q1). The author answered the plan's Q9 to Q11 (a) on 2026-11-17,
through the coordinator, and approved its one public item while building: **`PrAct::Review`**,
`r` in a pull request's buffer and on one in `*pull requests*`, as only the host knows which
pull request a list's line names. The number goes in `ReviewRequest::Open`'s `revision`, as
the plan said, with `ScopeKind::PullRequest`, which step 3 had left refused.

- **Opening:** `p` in the review menu (`review-pull-request`, `Person`, in the Revisions group)
  reads the number, a `#` before it allowed, then digits only, at most 18 and above 0, as
  `commands::review::pull_number` checks it for the command and the scope; `r` (`git-pr-review`, `Person`) takes the pull
  request of the buffer, or of the list's line. The menu counts nothing for `p`, as for `c`
  and `r`, and the review thread refuses to count one. An open review of that number is shown
  again and read again.
- **The sides (Q9), as built:** on the review's own thread (`review/pr.rs`), on open and on
  each `g` (Q10), never on a timer: `gh pr view N --repo R --json
  number,title,baseRefName,baseRefOid,headRefName,headRefOid,isCrossRepository`, `R` and the
  remote being the ones step 5a asks about, the branch's remote, else `origin`
  (`git::PullTarget`). `gh` runs on a thread of its own, `oso-review-gh`, so that the review's
  stop ends the wait at once and its comments are carried meanwhile; a run a stop left waiting
  is taken up by the next request of that pull request, so at most one runs per review. An answer of another
  number, or with an id not whole, is refused. **The old side is `git merge-base BASE HEAD`,
  amending this ADR's table**, which said "the PR's base commit": GitHub's "Files changed"
  shows the merge-base, and the base itself would show its later changes reversed. The new
  side is the head's tree, or the work tree when the head branch is the one checked out, the
  pull request is not a fork's, and **`HEAD` holds the head commit** (`merge-base
  --is-ancestor`): a branch behind the pull request shows its head commit, so that no commit
  pushed to it is hidden behind the work tree (the author's choice, from the security review).
- **Fetching:** only the side the clone lacks, `refs/pull/N/head` or `refs/heads/BASE`, with
  `git fetch --no-tags --recurse-submodules=no --no-auto-gc --no-write-commit-graph --refmap=
  --no-write-fetch-head -- REMOTE …`: objects alone. **`--no-write-fetch-head` amends the
  Decision's "into `FETCH_HEAD` only"** (the author's choice): git marks each ref fetched by
  name for merging, so a later `git merge FETCH_HEAD`, the person's or an agent's, would have
  taken a fork's commits. It runs as `Git::for_fetch`: the review's empty hooks directory and
  reads' variables, with the proxies, the SSH agent and a session of its own with no
  controlling terminal. The base branch must be a plain ASCII name git takes, so no refspec
  from GitHub can name a ref to write. The echo area says `Fetching #N's commits from REMOTE:
  closing the review stops it`; the fetch has no time limit, as the person's own has none,
  and the review's stop ends it (closing it, a newer request, the project no longer trusted),
  its comments carried meanwhile. A failed one says git's own last line, never a server's own
  error (`fatal: remote error: …`) or `remote:` words (`git::own_line`, shared with `f`). Still missing after it, the review says so and `g` asks
  again.
- **Where comments go (Q11):** the thread lists the worktrees and reports the one the head
  branch is checked out in whose `HEAD` holds the head commit (none for a fork's; at most four
  looked at, as git checks a branch out once; since 2026-12-20 also one whose branch has another name,
  ADR 0321, "The head's worktree by its commit, as amended"), and the
  review's message goes to the session there, else to the review's own as in step 12a; the
  session `C-u C-c C-c` picked still comes first, and a failed refresh forgets the worktree, so
  comments then go to the review's own. The echo area says `Reviewing #N, its head commit shows
  · BRANCH · TITLE`, or `checked out here, so the work tree shows`, the fixed words first and the
  branch and title after them, escaped, so neither reads as oso's; it is said again when any of
  them changes.
- **Step 4's refreshes:** a look, and a refresh that step 4's marks start, read the sides
  `gh` last gave (`Request::Refresh`'s `person` is false): only opening and the person's `g` ask
  `gh` (Q10). A pull request whose head is the work tree still follows the person's edits.
- **Decisions:** accept and reject refuse in a pull request's review, as in a branch's,
  commit's or range's (step 5): it compares commits, whatever its new side.
- **What moved into `git`**, as `review` may use no `vcs` or `sessions` (ADR 0038's layers):
  the remote pull requests are asked about, `git::PullTarget` (was `vcs::pr::work`'s
  `Target`); `GH_LIMIT`; and the worktree list, its run and parser, `git::worktrees` (was
  `sessions::worktree::porcelain`'s and `Repo::worktrees`' run), with `os_lossy`, the path
  decoding it shares with `porcelain`, in `git::path`. `Git::line` reads git's first line for
  the target and the pull request buffers, `Git::is_ancestor` asks `merge-base --is-ancestor`
  for the review, the worktree jobs and the branch delete, `git::own_line` picks git's own
  line for the review's fetch and `f`, and `Git::run_long_with` is `run_long` with a stop
  asked and a call between pieces, which the fetch uses. The worktree list's record is
  `ListedWorktree`. The worktree jobs' `gh` count of
  merged pull requests is now `MERGED_ASKED`, apart from `GH_LIMIT`, a time.
- **Deviations, approved through the coordinator:**
  - The plan's default number, the branch's own pull request, is not built: an empty answer is
    refused. Reviewing the branch checked out is what `b` does.
  - No timer runs `gh` (Q10): only opening and `g`.
  - A fetch still running when oso quits is not ended with it, as a status run's is through
    its ender: it runs in a session of its own with no terminal, writes only objects, and goes
    on until it ends or fails, nothing of oso stopping it then.
- **Left as they are:** a `g` while a fetch runs stops it and the refresh starts it again, the
  echo area saying so; objects fetched this way are reachable from no ref, so a later fetch may
  ask for them again until the person's own fetch brings the branch.
- **Tests:** the answer read by shape, whole ids only; against temporary repositories and a
  stand-in `gh`: the merge-base and the head's tree, the work tree for the head checked out
  here holding the head, and not for a fork's or a branch behind the pull request; the head
  branch's worktree, and none of a fork's or at another commit; a fetch from a bare repository
  holding `refs/pull/7/head`, with no ref moved, no `FETCH_HEAD` written and no fetch the next
  time; a pull request the remote lacks; a waiting `gh` run taken up again; an answer of another number or a short id; `gh`'s
  failure; a failed fetch's words, git's and not the server's; base names refused; a stop
  that ends a slow `gh`'s wait at once while carries are answered, and one that asks nothing;
  the echo area's words, escaped; the number's checks in the commands and the scope; where
  comments go; and an end-to-end flow, `review_pr`, that reviews a listed pull request with
  `r` and shows it again through the menu's `p`.

### Step 13: context lines

The author found hunks with no context hard to read: the "context on demand" of "Diffing" had
not been built. The author chose, on 2026-11-19 through the coordinator, three lines before and
after each hunk, as GitHub shows them, and more on demand, and answered the plan's six questions
(a). This amends "Diffing" and "Keys"; the model is unchanged, its hunks having no context.

- **Where the lines come from:** the reading's new side, which the view thread holds already;
  each unchanged line is the same on both sides, its old number following from the hunks around
  it. Where every 32nd line starts is kept per reading on the view thread, 4 bytes each, and a
  stretch's lines are read on from there. A side with fewer lines than its hunks say shows no
  context.
- **How they look:** a space for the sign and the line's text with no diff face, no band; no
  refinement, which marks words changed between lines and none is. Each stretch of unchanged
  lines not shown is one row, `⋯ N unchanged lines`, in the hunk header's face and band; a
  stretch of one line shows the line instead, as the row would take its room.
- **Highlighting (step 9):** the view tells the sides' highlighting which unchanged lines each
  file shows, and their runs are projected with the hunks' lines: the new side's in the unified
  text and the new pane, the old side's only while the panes are built, so that a file that only
  adds lines opens no old side for the unified text. A side whose runs are whole but lack a line
  shown since is opened again, as one lacking a line of a new reading is.
- **Hunks whose context meets (Q1):** the lines between them show once and no gap's row is
  between them, but each hunk keeps its own header, right above its changed lines: it holds the
  hunk's decision and is where `n`/`p`, `A`/`x`/`v` and `c` on a hunk act. Context before a hunk
  comes above its header; a hunk's cards stay under its changed lines, before the context after
  them.
- **Rows:** two row kinds in `oso_core::review`: `RowKind::Context { old, new }`, whose
  `Row::line()` is the new side's line and `Row::context()` both sides', and `RowKind::Gap { old,
  new, lines }`; and `Seek::Gap`, which looks in the line's own file alone, so that a key in a
  file with no gap that way walks no other file. A context row's place is its new side's line,
  found by either side's number, so the unified text and the panes map it as they map a changed
  line; a gap's is `Place::Gap`, the old lines it hid, found again while it hides any of them,
  else at the first of them. No motion stops on them; decisions say "Not on a hunk" there.
- **Keys (Q3):** `[` (`review-context-up`) shows 20 more lines above every cursor: off a gap's
  row, the last lines of the nearest gap above in its file, next to what is shown; on a gap's
  row, its first lines, above the row. `]` (`review-context-down`) the same below. `=`
  (`review-context-gap`) shows the whole gap at the cursor, or the nearest below. A number sets
  the count, its sign dropped; each `C-u` alone shows four times more; at most 10,000 a press,
  which `=` keeps too; a gap of no more shows whole. `M-x review-reset-context` (Q5) shows only
  the three lines again, in each cursor's file. They are `Change`: they show lines of a file the
  review read, as scrolling would. Each asks the host (`ReviewRequest::Context`) once a file and
  stretch, which tells the view thread (`Tell::Context`); the view lays out that file alone, and
  nothing when what it shows did not change.
- **What was asked, kept (Q4):** on the view thread, by the old side's numbers, sorted and
  joined, at most 256 stretches a file (past it, the topmost other than the one just asked
  goes): a refresh (step 4) against the same old side keeps them with no mapping, and a reading
  against another drops them. Not written in the saved review (step 6a): a resumed review shows
  three lines again. Unlike the filter and agent cards' fold, which the host holds (Q1), only the
  view keeps them: a key asks for the stretch the rows on screen give, so a key pressed again
  before the text it asked for is put in asks for lines all shown already. The view takes such
  a stretch as the next lines that way (amended on 2026-11-19, the author's choice): as many,
  next to the stretch shown that holds it, on its side where lines are still hidden, after it
  when both are and it ends that stretch or lies inside it. So every press shows more, as fast
  as the keys come.
- **Secrets:** a file that may hold secrets by its name, or whose reading was withheld, shows no
  context, as before; nor does a file whose open buffer may hold secrets or is withheld from
  agents. The host tells each view those buffers' files when they change (`Tell::HeldBuffers`,
  the rule sending and saving use), and the view drops such a file's context and gaps at once.
- **Comments (Q2):** none goes on a context line or a gap's row; `c` there says "Comments go on
  a changed line or a hunk's header". Line comments on context are left for later, as carrying
  and sending them need the line's text, which only a hunk's lines keep. `RET` (step 3) visits a
  context line's new side, `C-u RET` its old, and a gap's first hidden line.
- **Unaffected:** staging builds its own patch with its own three lines (`stage.rs`), and
  comments, decisions, viewed marks, sending and the agent tools go by hunks and changed lines,
  never by these rows. A binary or too large file, a conflicted one and a file with no hunks
  show no context and no gap's row.
- **Cost:** about six rows more a hunk, laid out on the view thread and counted with the text
  against its limit. A key costs the UI thread its cursors and the runs of each cursor's file;
  what it shows comes with the next text, which lays out that file again and assembles the
  review's text as any change does.
- **Public items:** `RowKind::Context`, `RowKind::Gap`, `Row::context`, `Seek::Gap` and
  `ReviewRequest::Context`.
- **Tests:** the layout (three lines, gaps at the file's edges and between hunks, hunks that
  join, a stretch of one line, line endings, invalid bytes, unchanged lines that read like a
  review's rows, both panes row for row, a side with fewer lines than its hunks), property tests
  that every unchanged line is shown or hidden once and in order and that any stretch asked is
  taken, each twice, the kept starts finding every line, a stretch asked again showing the
  next lines below, above and of a whole gap, and none where nothing beside it hides, what was asked kept across a reading against the
  same old side and dropped against another, the view told and told to forget, a file whose
  open buffer may hold secrets, context lines highlighted and lines shown later highlighted
  again, the rows' places and the file-bound gap seek, the keys' gaps and counts on every
  cursor, `c` refused, the files with no context, and a grid snapshot; and an end-to-end flow,
  `context_lines_show_around_a_hunk_and_the_context_keys_show_more`, that shows more lines with
  `[` and `]`, keeps them across `g`, hides them again and visits a context line.
