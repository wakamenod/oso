# 0209. Annotating a file with git blame

- Status: Accepted (the author, 2026-12-01)
- Date: 2026-12-01
- Extends [ADR 0127](0127-source-control-and-github.md)

## Context

The author wants Emacs's `C-x v g` (`vc-annotate`) in oso. oso has a git status, a graph of
commits with commit reviews ([ADR 0127](0127-source-control-and-github.md)) and a review's two
panes ([ADR 0201](0201-a-reviews-two-panes-show-whole-files.md)), but no blame. The author's
Emacs configuration does not change `vc-annotate`.

What Emacs does, read from its behaviour and documentation (Emacs is GPL: none of its code is
here):

- `vc-annotate` runs `git blame` on the file at its working revision and shows each line after
  its revision, author and date, in a buffer of its own, `*Annotate FILE (rev REV)*`.
- Each line is coloured by its commit's age: eighteen steps from red, the newest, through
  yellow and green to blue, the oldest. By default the scale spans the file's own oldest and
  newest commits. A light frame fills the lines' backgrounds in pale colours; a dark one draws
  their text in bright ones. Lines past the scale take its last colour.
- Its keys: `a` annotates the revision before the line's, `n` and `p` the next and the previous
  revision, `j` the line's revision, `w` the working revision; `l` shows the file's log from
  the line's revision, under the file's name there, `d` and `=` its diff of the file, `D` of the
  whole commit, `f` the file as that revision holds it; `v` hides the columns, `g` reads it
  again, `RET` goes to the line in the file. It has no key for the repository's log, which
  `C-x v L` shows beside `C-x v l`'s file log.
- Its lines are not the buffer's when the buffer changed: `RET` only warns that they may differ.

Zed and VS Code's GitLens draw blame in a gutter beside the file's own text, GitLens with a
heatmap bar, hot to cold; both show the author and a relative date.

## Decision

### The annotation (step 1)

- **`git-annotate`** (`Person`, `C-x v g`) shows `*annotate: NAME*`, an internal, read-only
  buffer of `Mode::GitBlame` that does not wrap, one per file, listed by `C-x b` and killed by
  `C-x k`, in the selected window, at the line point was on. A separate buffer, as Emacs's, not
  a gutter (the author's choice, 2026-12-01).
- **What it annotates** (the author's choice): the buffer's text as it is now, unsaved edits
  too, given to `git blame --contents -` from `HEAD`. A line no commit has says `uncommitted`.
  `C-u C-x v g` reads a revision in a prompt and annotates the file as that commit holds it.
- **Each line** is the file's line after its columns, in Emacs's shape, `HASH (AUTHOR DATE
  LINE) ` (the author's choice, 2026-12-01, after comparing it with their Emacs; first ` │ `
  after the id, date and author): the commit's first 8 hex digits, the author padded to the
  widest author's cells in the annotation, as `git blame` aligns them, and cut at 12 (the
  author's choice, 2026-12-01; first always 12), measured in display cells after escaping, the
  author's date as `YYYY-MM-DD` in local time (the graph's), and the line's
  number, right-aligned to the last one's. A name column comes after the digits, before `(`,
  only when a line came from another name of the file, as `git blame` adds one. A line no
  commit has leaves the digits blank and says `uncommitted` in place of the author and date.
  An empty line ends at `)`, with no space to show as trailing whitespace.
  Line `n` of the annotation is line `n` of the file, so the gutter's numbers are the file's.
  Names and authors are escaped on one line.
- **The colours are Emacs's** (the author's choice): eighteen ages spread evenly from the
  newest of the file's commits to the oldest, `GitAge0` to `GitAge17`, red to blue, and
  `GitUncommitted` in magenta, which no age takes. Only the line's own text takes its age, as
  in Emacs, which colours what follows the columns: the columns keep the text's own face, but
  for `uncommitted` in its own (the author's choice, 2026-12-01; first the whole line, columns
  too). A dark theme (dark and dusk) draws the text in the age's colour; a light theme fills the
  cells of the text alone, not the columns nor past the line's end, so an empty line has no
  fill, as Emacs's light `vc-annotate` fills the text's background, behind the current line's
  band, as Emacs's `hl-line` shows over it. The file's syntax colours do not show, as in
  Emacs. The age fills are among the fills highlighted text keeps its face on
  (`SYNTAX_FILLS`): until 2026-12-01 they were not, and a dark theme drew every line in the
  text's colour.
- **Two exceptions to the theme rules**, the author's choice on 2026-12-01, for the reason
  ADR 0201 gave for the current hunk's bands:
  - In the dark themes an age's text is held to 4.5:1 (WCAG's AA) on the background and the
    current line's band, not the 7:1 of highlighted text: at 7:1 dusk keeps 3 of Emacs's 18
    colours and the rest turn so pale that the ages cannot be told apart. Only the steps that
    fall short change, made paler at the same hue: in dark the two bluest, in dusk the three
    reddest and the four bluest.
  - In the light theme Emacs's three yellowest fills, which are nearly oso's off-white
    background, are darkened at the same hue to the fills' step of 0.02 in OKLab lightness.
  The text on every light fill keeps 7:1, and an escape's label and a whitespace mark keep
  their floors on them.
- **Keys** (step 1): `RET` (`git-annotate-visit`) goes to the same line in the file, and says
  when the lines may differ: the buffer changed since, or a revision is annotated. `v`
  (`git-annotate-toggle-columns`) hides or shows the columns, laid out again without git. `g`
  (`git-annotate-refresh`) reads it again. `q` leaves it. Each is `Person`.
- **Staying right** (the author's choice): the text is what it was when read. Once the file's
  buffer changes, the modeline says `stale: g reads it again`. The person's save of the buffer
  reads a stale annotation again while a window shows it; an agent's save only leaves it stale,
  as a status's (ADR 0118). An annotation of a revision says `at ID` in its modeline.
- **Reading:** on a thread of the annotation's own, `oso-vcs-blame`, through git's runner with
  a read's git, as the graph's: only in a trusted project, its root looked at before each read,
  the repository's top the root, the empty hooks directory, and `git blame --porcelain
  --no-textconv`, as a textconv filter runs a program the repository's configuration names. A
  revision must not read as an option and is resolved to a commit's id before git sees it. The
  path is the file's under the root, as git names it, after `--`. No `-M` or `-C` (the author's
  choice): git follows a whole file's renames on its own.
- **Bounds:** a file of more than 100,000 lines is not annotated; at most 32 MiB of text is given
  to git and 64 MiB of its output read, past which nothing is shown; git is killed after 60 s,
  not a read's 10 s, as a long history takes time. Only the latest request is answered; one
  that an annotation no longer needs runs to its end or its limit, and its text is freed off
  the UI thread.
- **Secrets:** a buffer that may hold secrets, by its verdict or its name, is not annotated
  (ADR 0028, ADR 0044); its text never goes to git.

### Moving between revisions (step 2)

`a`, `n`, `p`, `j` and `w` annotate another revision of the file in the same buffer, following
the file's renames; `L` (first `l`, until step 4) shows the line's commit in the graph, `d` and
`=` review the line's commit at the file, `D` the whole commit (ADR 0122's review, read-only).
As built:

- **What a line is** comes from a table laid out with the text, never from the text: each
  line's commit, the file's name in it, and the commit before it that held its lines, as
  `git blame --porcelain` says in its `previous` field.
- **`a`** (`git-annotate-previous-to-line`) annotates that earlier commit under the name the
  file had there; a commit with none, as the first, says so. **`j`**
  (`git-annotate-revision-at-line`) annotates the line's commit. **`w`** (`git-annotate-working`)
  annotates the buffer's text again. Each keeps point on the same line, as Emacs does.
- **`n` and `p`** (`git-annotate-next-revision`, `git-annotate-previous-revision`; a prefix
  argument steps that many) step through the file's history, read on the annotation's thread
  with `git log --follow -z --format=%H --name-only HEAD -- PATH`, at most 10,000 commits and 4
  MiB: each commit that changed the file, newest first, with its name there. From the buffer's
  text, `p` is the newest of them. A revision shown that changed nothing in the file, as one
  typed after `C-u`, is placed at the newest commit before it that did (`git rev-list
  --max-count=1`). A step past either end says so and keeps the text shown.
- **`L`** (`git-annotate-log`) shows the graph from the line's commit, point on it: the
  repository's commits, as `C-x v l o` with that id would. Its key was `l` until step 4.
- **`d` and `=`** (`git-annotate-diff`) open ADR 0122's review of the line's commit with the
  review's filter set to the file's name, so it shows that file; **`D`**
  (`git-annotate-changeset-diff`) the same review with no filter, every file.
- A line no commit has offers no commit to `j`, `L`, `d` and `D`, and says so.
- While a read is under way, `a`, `j`, `L`, `d` and `D` say `Annotating... wait for it`: a
  line's commit is the text shown's, which the text coming may change. Emacs reads at once, so
  it has no such wait.
- Every command is `Person`, as each runs git or opens a review or the graph. A commit's id goes
  to git whole, as git gave it.

### The file at a revision (step 3)

`f` shows the file as the line's commit holds it, in a read-only buffer with the file's
highlighting. As built:

- **`f`** (`git-annotate-find-revision`) reads the file on the annotation's thread with `git
  cat-file blob ID:NAME`, the line's commit's whole id and the file's name there, and builds it
  as a file's text is loaded, off the UI thread. It goes into ADR 0122's side buffer, the one a
  review's `M-RET` shows a side in: internal, read-only, highlighted as `Mode::for_path` names
  the mode from the name, `*NAME at ID*`, in the selected window, at the line's line in that
  commit, which `git blame --porcelain` gives first on each line's header.
- **Secrets:** a name there that may hold secrets is not read (ADR 0044), as the buffer's text
  is not withheld from the agent channel; the file's current name was judged when it was
  annotated, and its earlier names are judged here.
- **Size and kind:** at most 8 MiB, a review's side's bound (`MAX_BLOB`): past it, or with a NUL
  in its first 8,000 bytes as git judges a binary file, it says so and shows nothing.
- **Lifetime:** the annotation keeps the buffers `f` made and lets each go, freed off the UI
  thread, once no window shows it, and all of them when it goes. Being internal, they are not
  in `C-x b`'s list; `f` shows one again.
- A line no commit has, and a read under way, are refused as for `j`. `f` is `Person`.

### The file's log (step 4)

The author asked for the file's own history, as Emacs's `l` shows it, and chose Emacs's keys on
2026-12-05: `l` shows the file's log, and the repository's graph moves to `L`, as Emacs has
`C-x v l` for a file's log and `C-x v L` for the repository's. As built:

- **`l`** (`git-annotate-file-log`) shows the commits that changed the file from the line's
  commit, newest first, following its renames: the graph's read (ADR 0127, step 4) with
  `--follow`, the line's commit's whole id and the file's name in that commit after `--`, with
  `GIT_LITERAL_PATHSPECS`, so that no name is read as a pattern. Its pages, bounds and thread are
  the graph's.
- **Where:** in the project's `*graph: NAME*`, in place of what it showed, as Emacs's one
  `*vc-change-log*` serves both logs; its heading says `Commits of NAME from ID, following its
  renames`, and point is on its first commit, the line's. The graph's keys work on its rows:
  `RET` reviews a commit, `g` reads the file's log again, `a` shows every ref instead.
- **One lane:** with `--follow` git gives each commit's own parents, which need not be the
  commit before it that changed the file, so lanes waiting for them would never end, where git's
  own `--graph` draws `...`. A file's log draws one lane through its rows instead.
- A line no commit has, and a read under way, are refused as for `L`. `l` is `Person`. It shows
  commits, not the file's text, so the file's earlier names are not judged for secrets.
- **Filters** (ADR 0127, step 4c): a file's log takes the graph's filters too, which stay
  through it until cleared, its heading naming them.

### Deviations from Emacs

1. The annotation shows in the selected window, as oso's status and graph do, not in another
   window.
2. A line no commit has says `uncommitted` in magenta, not Emacs's `Not Committed Yet` in the
   newest colour.
3. The id is 8 hex digits and an author past 12 cells is cut; Emacs shows git's own
   abbreviation and the longest author whole.
4. There is no menu to change the scale's span: it is always the file's own.
5. `d` shows the commit's review filtered to the file: the filter keeps every file whose name
   holds each word of the file's, so a longer name that holds it shows too.
6. `n` past the newest commit says so, as Emacs does, and does not go on to the buffer's text:
   `w` does.
7. `l` shows every commit of the file's from the line's, not that commit's entry alone, as
   Emacs's first shows it; and `L` shows the repository's graph from the line's commit, a key
   Emacs's annotation does not have. Until step 4, `l` showed that graph.

## Changes to accepted ADRs

- [ADR 0127](0127-source-control-and-github.md): source control gains `C-x v g` and the
  annotation; its status line says it is extended by this ADR.

## Public items

The author approved these on 2026-12-01, through the coordinator:

- `oso_core::buffer::Mode::GitBlame`.
- `oso_core::syntax::Highlight::{GitAge0..GitAge17, GitUncommitted}`.
- `oso_core::editor::{BlameTarget, BlameAct}` and `GitRequest::{Blame, BlameAct}`.
- `oso_core::editor::Editor::{add_git_blame, git_blame_of}`; `set_git_text` takes an
  annotation too.
- `oso_core::editor::ReviewCells::ages`: an annotation's rows by age, which the host fills.
- `oso_render::Face::{GitAge0..GitAge17, GitUncommitted}`.
- Step 2: `BlameAct::{Step { by }, PreviousToLine, RevisionAtLine, Working, Log, Diff,
  ChangesetDiff}`; step 3: `BlameAct::FindRevision`; step 4 (2026-12-05): `BlameAct::FileLog`.

## Steps

One pull request each, each after the one before is merged.

1. The annotation, its colours, `C-x v g` and `C-u C-x v g`, `RET`, `v`, `g` and `q`, the stale
   mark and the read after a save.
2. `a`, `n`, `p`, `j`, `w`, `l`, `d`, `=` and `D`.
3. `f` and the file at a revision.
4. `l`, the file's log, and `L` the graph.

## Consequences

- A file's history is a key away, in Emacs's colours, beside the graph and the reviews.
- The light theme fills up to 19 more lists of cells behind the text, a rectangle for each
  run of one age on a row; a dark theme's fills are its background and draw nothing that
  shows.
- Two more exceptions to the theme rules, each held by a test.

## Alternatives considered

- **A gutter beside the file's own text,** as Zed's and GitLens's: it keeps the syntax colours
  and follows edits, but changes the gutter and the drawing of every file's window, and moving
  between revisions does not fit a file's buffer. It can come later in an ADR of its own.
- **Ten steps, and only the columns coloured:** kept the code's colours and 7:1 everywhere; the
  author chose Emacs's look.
- **The file on disk, or `HEAD`:** an unsaved edit would shift the lines from what the person
  sees.
